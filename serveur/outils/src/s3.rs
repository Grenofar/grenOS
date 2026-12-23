//! Les fichiers du stockage commun, par le Garage de CE serveur. Les mêmes
//! gestes que `stockage.rs`, pour que la fenêtre soit la même.
//!
//! Garage parle S3, la langue d'Amazon que beaucoup de programmes connaissent.
//! On n'en parle ici que cinq mots (lister, lire, écrire, copier, effacer), à
//! 127.0.0.1 : pas besoin d'une bibliothèque entière.

use crate::garage::{PORT_S3, SEAU};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Un chemin de la fenêtre → un nom dans Garage. Garage n'a pas de dossiers,
/// seulement des noms avec des « / » : pas de « .. », pas de « // ».
pub fn cle(chemin: &str) -> Result<String, String> {
    let c = chemin.trim_matches('/');
    if c.split('/').any(|m| m == ".." || m == "." || (m.is_empty() && !c.is_empty())) || c.len() > 1000 || c.contains(['\0', '\n', '\r', '\\']) {
        return Err("Ce nom est refusé.".into());
    }
    Ok(c.into())
}

fn hexa(o: &[u8]) -> String {
    crate::appairage::hexa(o)
}

fn hmac(k: &[u8], t: &str) -> Vec<u8> {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(k).expect("clé HMAC");
    m.update(t.as_bytes());
    m.finalize().into_bytes().to_vec()
}

fn encoder(t: &str, barre: bool) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) || (b == b'/' && !barre) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// (année, mois, jour) de ce nombre de jours depuis 1970.
fn jour(j: i64) -> (i64, i64, i64) {
    let z = j + 719_468;
    let e = z.div_euclid(146_097);
    let r = z.rem_euclid(146_097);
    let a = (r - r / 1460 + r / 36_524 - r / 146_096) / 365;
    let d = r - (365 * a + a / 4 - a / 100);
    let m = (5 * d + 2) / 153;
    let mois = if m < 10 { m + 3 } else { m - 9 };
    (a + e * 400 + i64::from(mois <= 2), mois, d - (153 * m + 2) / 5 + 1)
}

/// « 2026-12-22T19:16:37.591Z » → secondes depuis 1970.
fn date(t: &str) -> u64 {
    let n: Vec<i64> = t.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect();
    if n.len() < 6 {
        return 0;
    }
    let (a, m) = if n[1] <= 2 { (n[0] - 1, n[1] + 9) } else { (n[0], n[1] - 3) };
    let r = a.rem_euclid(400);
    let jours = a.div_euclid(400) * 146_097 + r * 365 + r / 4 - r / 100 + (153 * m + 2) / 5 + n[2] - 1 - 719_468;
    (jours * 86_400 + n[3] * 3600 + n[4] * 60 + n[5]).max(0) as u64
}

struct Demande<'a> {
    methode: &'a str,
    cle: &'a str,
    question: Vec<(&'a str, String)>,
    copie_de: Option<String>,
}

/// La signature d'Amazon, version 4. `quand` : « 20261222T191637Z ».
fn signer(d: &Demande, hote: &str, quand: &str, acces: &str, secret: &str) -> (String, String, String) {
    let chemin = format!("/{SEAU}{}{}", if d.cle.is_empty() { "" } else { "/" }, encoder(d.cle, false));
    let mut q: Vec<String> = d.question.iter().map(|(k, v)| format!("{}={}", encoder(k, true), encoder(v, true))).collect();
    q.sort();
    let q = q.join("&");
    let corps = "UNSIGNED-PAYLOAD";
    let (copie, noms) = match &d.copie_de {
        Some(c) => (format!("x-amz-copy-source:{c}\n"), "host;x-amz-content-sha256;x-amz-copy-source;x-amz-date"),
        None => (String::new(), "host;x-amz-content-sha256;x-amz-date"),
    };
    let canonique = format!("{}\n{chemin}\n{q}\nhost:{hote}\nx-amz-content-sha256:{corps}\n{copie}x-amz-date:{quand}\n\n{noms}\n{corps}", d.methode);
    let portee = format!("{}/garage/s3/aws4_request", &quand[..8]);
    let a_signer = format!("AWS4-HMAC-SHA256\n{quand}\n{portee}\n{}", hexa(&Sha256::digest(canonique.as_bytes())));
    let k = ["garage", "s3", "aws4_request"].iter().fold(hmac(format!("AWS4{secret}").as_bytes(), &quand[..8]), |k, x| hmac(&k, x));
    let signature = hexa(&hmac(&k, &a_signer));
    (chemin, q, format!("AWS4-HMAC-SHA256 Credential={acces}/{portee}, SignedHeaders={noms}, Signature={signature}"))
}

struct Reponse {
    code: u16,
    taille: Option<u64>,
    corps: Box<dyn Read>,
}

/// Le corps « en tranches » d'HTTP : une taille en hexadécimal, puis la tranche.
struct Tranches<R> {
    de: R,
    reste: u64,
    fini: bool,
}
impl<R: BufRead> Read for Tranches<R> {
    fn read(&mut self, t: &mut [u8]) -> std::io::Result<usize> {
        if self.reste == 0 && !self.fini {
            let mut l = String::new();
            self.de.read_line(&mut l)?;
            if l.trim().is_empty() {
                l.clear();
                self.de.read_line(&mut l)?;
            }
            self.reste = u64::from_str_radix(l.trim().split(';').next().unwrap_or(""), 16).map_err(|_| std::io::Error::other("réponse illisible"))?;
            self.fini = self.reste == 0;
        }
        if self.fini {
            return Ok(0);
        }
        let n = (&mut self.de).take(self.reste).read(t)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        self.reste -= n as u64;
        Ok(n)
    }
}

/// L'heure, comme la signature la veut.
fn maintenant() -> String {
    let s = SystemTime::now().duration_since(UNIX_EPOCH).map(|x| x.as_secs() as i64).unwrap_or(0);
    let (a, m, j) = jour(s.div_euclid(86_400));
    format!("{a:04}{m:02}{j:02}T{:02}{:02}{:02}Z", s / 3600 % 24, s / 60 % 60, s % 60)
}

/// Ce serveur accepte-t-il cette clé ? None : il ne répond pas.
fn accepte(hote: &str, acces: &str, secret: &str) -> Option<bool> {
    let d = Demande { methode: "GET", cle: "", question: vec![("list-type", "2".into()), ("max-keys", "1".into())], copie_de: None };
    let quand = maintenant();
    let (chemin, q, sceau) = signer(&d, hote, &quand, acces, secret);
    let mut flux = TcpStream::connect_timeout(&hote.parse().ok()?, Duration::from_secs(1)).ok()?;
    flux.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    write!(flux, "GET {chemin}?{q} HTTP/1.1\r\nHost: {hote}\r\nConnection: close\r\nx-amz-date: {quand}\r\nx-amz-content-sha256: UNSIGNED-PAYLOAD\r\nAuthorization: {sceau}\r\n\r\n").ok()?;
    let mut l = String::new();
    BufReader::new(flux).read_line(&mut l).ok()?;
    Some(l.split(' ').nth(1)? == "200")
}

/// Une clé neuve met un instant à arriver chez les autres serveurs. On ne la
/// donne qu'une fois acceptée par tous ceux qui répondent, cinq secondes au plus.
pub fn attendre_cle(hotes: &[String], acces: &str, secret: &str) {
    let debut = std::time::Instant::now();
    for h in hotes {
        while accepte(h, acces, secret) == Some(false) && debut.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn demander(d: Demande, corps: Option<(&mut dyn Read, u64)>) -> Result<Reponse, String> {
    let (acces, secret) = crate::garage::cle_locale()?;
    let muet = |_| "Le stockage commun de ce serveur ne répond pas : est-il allumé ?".to_string();
    let hote = format!("127.0.0.1:{PORT_S3}");
    let mut flux = TcpStream::connect(&hote).map_err(muet)?;
    // Garage attend parfois un serveur éteint avant de répondre sans lui.
    flux.set_read_timeout(Some(Duration::from_secs(120))).ok();
    let quand = maintenant();
    let (chemin, q, sceau) = signer(&d, &hote, &quand, &acces, &secret);
    let mut tete = format!("{} {chemin}{}{q} HTTP/1.1\r\nHost: {hote}\r\nConnection: close\r\nx-amz-date: {quand}\r\nx-amz-content-sha256: UNSIGNED-PAYLOAD\r\nAuthorization: {sceau}\r\n", d.methode, if q.is_empty() { "" } else { "?" });
    if let Some(c) = &d.copie_de {
        tete += &format!("x-amz-copy-source: {c}\r\n");
    }
    if corps.is_some() || d.methode == "PUT" {
        tete += &format!("Content-Length: {}\r\n", corps.as_ref().map_or(0, |c| c.1));
    }
    flux.write_all((tete + "\r\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut court = false;
    if let Some((de, n)) = corps {
        // Un refus arrive parfois avant la fin de l'envoi : la réponse le dira.
        court = std::io::copy(&mut de.take(n), &mut flux).map(|x| x != n).unwrap_or(false);
    }
    if court {
        return Err("l'envoi s'est interrompu".into());
    }
    let mut lit = BufReader::new(flux);
    let mut l = String::new();
    lit.read_line(&mut l).map_err(|_| "Le stockage commun met trop longtemps à répondre.".to_string())?;
    let code = l.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or("Le stockage commun a coupé la conversation.")?;
    let (mut taille, mut tranches) = (None, false);
    loop {
        l.clear();
        lit.read_line(&mut l).map_err(|e| e.to_string())?;
        let Some((k, v)) = l.trim_end().split_once(':') else { break };
        match k.to_ascii_lowercase().as_str() {
            "content-length" => taille = v.trim().parse().ok(),
            "transfer-encoding" => tranches = v.to_ascii_lowercase().contains("chunked"),
            _ => {}
        }
    }
    let corps: Box<dyn Read> = if tranches { Box::new(Tranches { de: lit, reste: 0, fini: false }) } else { Box::new(lit.take(taille.unwrap_or(u64::MAX))) };
    let mut r = Reponse { code, taille, corps };
    if !(200..300).contains(&code) {
        let mut t = String::new();
        let _ = (&mut r.corps).take(8192).read_to_string(&mut t);
        return Err(expliquer(code, &t));
    }
    Ok(r)
}

fn expliquer(code: u16, t: &str) -> String {
    match (code, balise(t, "Code").as_str()) {
        (404, _) => "Ce fichier n'existe plus.".into(),
        (503, _) => "Trop de serveurs du stockage commun sont éteints pour ça. Lire reste possible, tant qu'il reste une copie.".into(),
        (403, _) => "Le stockage commun a refusé la clé de ce serveur.".into(),
        (_, c) if c.contains("Storage") || t.contains("space") => "Il n'y a plus de place dans le stockage commun.".into(),
        _ => format!("Le stockage commun a refusé ({code}). {}", balise(t, "Message")),
    }
}

/// Le texte de la première balise de ce nom, ses « &amp; » rendus.
fn balise(t: &str, nom: &str) -> String {
    let (o, f) = (format!("<{nom}>"), format!("</{nom}>"));
    t.split_once(&o).and_then(|(_, r)| r.split_once(&f)).map(|(x, _)| x.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&")).unwrap_or_default()
}

fn blocs<'a>(t: &'a str, nom: &str) -> Vec<&'a str> {
    let (o, f) = (format!("<{nom}>"), format!("</{nom}>"));
    t.split(o.as_str()).skip(1).filter_map(|x| x.split_once(f.as_str()).map(|(y, _)| y)).collect()
}

/// Tout ce qui commence par `debut` : (nom, taille, date), et les « dossiers »
/// si on s'arrête au premier « / ».
fn lister(debut: &str, un_niveau: bool) -> Result<(Vec<(String, u64, u64)>, Vec<String>), String> {
    let (mut fichiers, mut dossiers, mut suite) = (Vec::new(), Vec::new(), None::<String>);
    loop {
        let mut question = vec![("list-type", "2".to_string()), ("prefix", debut.to_string())];
        if un_niveau {
            question.push(("delimiter", "/".into()));
        }
        if let Some(s) = suite.take() {
            question.push(("continuation-token", s));
        }
        let mut t = String::new();
        demander(Demande { methode: "GET", cle: "", question, copie_de: None }, None)?.corps.read_to_string(&mut t).map_err(|e| e.to_string())?;
        fichiers.extend(blocs(&t, "Contents").iter().map(|c| (balise(c, "Key"), balise(c, "Size").parse().unwrap_or(0), date(&balise(c, "LastModified")))));
        dossiers.extend(blocs(&t, "CommonPrefixes").iter().map(|c| balise(c, "Prefix")));
        if balise(&t, "IsTruncated") != "true" || fichiers.len() + dossiers.len() > 20_000 {
            return Ok((fichiers, dossiers));
        }
        suite = Some(balise(&t, "NextContinuationToken")).filter(|s| !s.is_empty());
        if suite.is_none() {
            return Ok((fichiers, dossiers));
        }
    }
}

fn dossier(chemin: &str) -> Result<String, String> {
    cle(chemin).map(|c| if c.is_empty() { c } else { c + "/" })
}

pub fn liste(chemin: &str) -> Result<Value, String> {
    let d = dossier(chemin)?;
    let (f, s) = lister(&d, true)?;
    if !d.is_empty() && f.is_empty() && s.is_empty() {
        return Err("Ce dossier n'existe plus.".into());
    }
    let mut v: Vec<(bool, String, u64, u64)> = s.iter().map(|x| (false, x[d.len()..].trim_end_matches('/').to_string(), 0, 0)).collect();
    v.extend(f.into_iter().filter(|(n, ..)| *n != d).map(|(n, t, q)| (true, n[d.len()..].to_string(), t, q)));
    v.sort_by(|a, b| (a.0, a.1.to_lowercase()).cmp(&(b.0, b.1.to_lowercase())));
    Ok(json!(v.iter().map(|(f, n, t, q)| json!({"nom": n, "dossier": !f, "taille": t, "date": q})).collect::<Vec<_>>()))
}

/// Y a-t-il quelque chose à ce nom, fichier ou dossier ?
fn pris(chemin: &str) -> Result<bool, String> {
    let c = cle(chemin)?;
    let (f, d) = lister(&c, true)?;
    Ok(f.iter().any(|x| x.0 == c) || d.contains(&format!("{c}/")))
}

fn ecrire(nom: &str, corps: &mut dyn Read, taille: u64) -> Result<(), String> {
    demander(Demande { methode: "PUT", cle: nom, question: Vec::new(), copie_de: None }, Some((corps, taille))).map(|_| ())
}

fn oter(nom: &str) -> Result<(), String> {
    demander(Demande { methode: "DELETE", cle: nom, question: Vec::new(), copie_de: None }, None).map(|_| ())
}

/// Un dossier vide est un fichier vide dont le nom finit par « / » : c'est
/// l'usage de S3, et les autres programmes le comprennent.
pub fn creer(chemin: &str) -> Result<Value, String> {
    let d = dossier(chemin)?;
    if d.is_empty() || pris(chemin)? {
        return Err("Ce nom est déjà pris.".into());
    }
    ecrire(&d, &mut std::io::empty(), 0).map(|_| json!(true))
}

/// Un fichier, ou tout ce qu'un dossier contient.
fn contenu(chemin: &str) -> Result<Vec<String>, String> {
    let c = cle(chemin)?;
    if c.is_empty() {
        return Err("Le stockage commun lui-même ne se touche pas.".into());
    }
    let mut v: Vec<String> = lister(&format!("{c}/"), false)?.0.into_iter().map(|x| x.0).collect();
    if v.is_empty() {
        v.push(c);
    }
    Ok(v)
}

pub fn effacer(chemin: &str) -> Result<Value, String> {
    contenu(chemin)?.iter().try_for_each(|n| oter(n)).map(|_| json!(true))
}

pub fn renommer(de: &str, vers: &str) -> Result<Value, String> {
    let (a, b) = (cle(de)?, cle(vers)?);
    if b.is_empty() || pris(vers)? {
        return Err("Ce nom est déjà pris.".into());
    }
    // Copier tout, PUIS effacer : une coupure au milieu laisse deux copies,
    // jamais zéro.
    let noms = contenu(de)?;
    for n in &noms {
        demander(Demande { methode: "PUT", cle: &format!("{b}{}", &n[a.len()..]), question: Vec::new(), copie_de: Some(format!("/{SEAU}/{}", encoder(n, false))) }, None)?;
    }
    noms.iter().try_for_each(|n| oter(n)).map(|_| json!(true))
}

pub fn recevoir(chemin: &str, taille: u64, entree: &mut dyn Read) -> Result<(), String> {
    let c = cle(chemin)?;
    if c.is_empty() {
        return Err("Ce nom est refusé.".into());
    }
    ecrire(&c, entree, taille)
}

pub fn donner(chemin: &str, vers: &mut dyn Write) -> Result<(), String> {
    let c = cle(chemin)?;
    let mut r = demander(Demande { methode: "GET", cle: &c, question: Vec::new(), copie_de: None }, None)?;
    let n = r.taille.filter(|_| r.code == 200).ok_or("Ce fichier ne dit pas sa taille.")?;
    writeln!(vers, "{n}").and_then(|_| std::io::copy(&mut r.corps, vers)).and_then(|_| vers.flush()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn une_cle_neuve_attend_d_etre_connue() {
        // Un serveur qui refuse deux fois, puis accepte.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let hote = l.local_addr().unwrap().to_string();
        let f = std::thread::spawn(move || {
            for code in ["403 Forbidden", "403 Forbidden", "200 OK"] {
                let (mut c, _) = l.accept().unwrap();
                let mut lit = BufReader::new(c.try_clone().unwrap());
                let mut t = String::new();
                while lit.read_line(&mut t).unwrap() > 2 {}
                assert!(t.starts_with("GET /commun?list-type=2&max-keys=1 HTTP/1.1") && t.contains("Credential=GKlea/"), "{t}");
                write!(c, "HTTP/1.1 {code}\r\nContent-Length: 0\r\n\r\n").unwrap();
            }
        });
        // Le premier est éteint : on ne l'attend pas.
        attendre_cle(&["127.0.0.1:1".into(), hote], "GKlea", "secret");
        f.join().unwrap();
    }

    #[test]
    fn les_noms() {
        assert_eq!(cle("/photos/été.jpg").unwrap(), "photos/été.jpg");
        assert!(cle("a/../b").is_err() && cle("a//b").is_err() && cle("a\nb").is_err() && cle("").unwrap().is_empty());
        assert_eq!(encoder("photos/été 1.jpg", false), "photos/%C3%A9t%C3%A9%201.jpg");
        assert_eq!(encoder("a/b", true), "a%2Fb");
    }

    #[test]
    fn les_dates() {
        assert_eq!(date("2026-12-22T19:16:37.591Z"), 1_797_966_997);
        assert_eq!(jour(1_797_966_997 / 86_400), (2026, 12, 22));
        for j in [0, 59, 60, 11_016, 19_782, 20_000, 40_000] {
            let (a, m, d) = jour(j);
            assert_eq!(date(&format!("{a:04}-{m:02}-{d:02}T00:00:00Z")), j as u64 * 86_400);
        }
    }

    /// Le calcul d'Amazon, comparé à une signature faite par curl
    /// (--aws-sigv4) pour la même demande.
    #[test]
    fn la_signature() {
        let d = Demande { methode: "GET", cle: "", question: vec![("list-type", "2".into()), ("prefix", "photos/".into()), ("delimiter", "/".into())], copie_de: None };
        let (chemin, q, s) = signer(&d, "127.0.0.1:3900", "20261222T191637Z", "GKlea", "secret");
        assert_eq!((chemin.as_str(), q.as_str()), ("/commun", "delimiter=%2F&list-type=2&prefix=photos%2F"));
        assert_eq!(s, "AWS4-HMAC-SHA256 Credential=GKlea/20261222/garage/s3/aws4_request, SignedHeaders=host;x-amz-content-sha256;x-amz-date, Signature=080fa39bc1959e1f3209c307120760f2d60681426da999aec0180191a3b14de8");
    }

    #[test]
    fn les_reponses() {
        let t = "<A><Contents><Key>a&amp;b.txt</Key><Size>5</Size></Contents><Contents><Key>c</Key></Contents><CommonPrefixes><Prefix>photos/</Prefix></CommonPrefixes></A>";
        assert_eq!(blocs(t, "Contents").iter().map(|c| balise(c, "Key")).collect::<Vec<_>>(), ["a&b.txt", "c"]);
        let mut o = String::new();
        Tranches { de: BufReader::new(&b"5\r\nsalut\r\n3;x=1\r\n toi\r\n0\r\n\r\n"[..]), reste: 0, fini: false }.read_to_string(&mut o).unwrap_err();
        o.clear();
        Tranches { de: BufReader::new(&b"5\r\nsalut\r\n4;x=1\r\n toi\r\n0\r\n\r\n"[..]), reste: 0, fini: false }.read_to_string(&mut o).unwrap();
        assert_eq!(o, "salut toi");
    }
}
