//! Les clés d'accès (passkeys) de grenOS : ce qui les garde et les signe
//! (4 décembre, en Rust le 10 décembre — porté de cles_acces.py).
//!
//! Grenofar : « ajoute un système de clé d'accès, direct dans le PC ou un QR
//! code à scanner pour en utiliser une depuis son mobile, comme Windows ».
//!
//! Firefox et Chromium parlent à une clé de sécurité USB (FIDO2). grenOS leur
//! en présente une, VIRTUELLE : grenos-cles-acces-relais (root) crée un
//! périphérique HID par /dev/uhid, et grenos-cles-acces (dans la session) lui
//! répond. Ce module ne fait ni HID ni fenêtre : le CBOR, le magasin des
//! clés, et les réponses CTAP2 (getInfo, makeCredential, getAssertion).
//!
//! LES CLÉS sont dans ~/.local/share/grenos/cles-acces.json (0600), une paire
//! P-256 (ES256) par site, la privée en PKCS#8 DER (hexadécimal) — le MÊME
//! fichier qu'avant : les clés créées par la version Python marchent telles
//! quelles. Elles ne se synchronisent pas (drapeaux BE/BS à zéro). Le fichier
//! retient aussi les identifiants des clés vues passer par un TÉLÉPHONE (voir
//! `sonder`).

use p256::ecdsa::signature::Signer;
use p256::elliptic_curve::Generate;
use p256::ecdsa::{Signature, SigningKey};
use p256::pkcs8::{DecodePrivateKey, EncodePrivateKey};
use serde_json::{json, Value as Json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// L'identifiant du modèle d'authentificateur (AAGUID), fixe pour grenOS.
pub const AAGUID: [u8; 16] = *b"grenOS access-k1";

pub const OK: u8 = 0x00;
pub const ERR_INVALID_COMMAND: u8 = 0x01;
pub const ERR_INVALID_PARAMETER: u8 = 0x02;
pub const ERR_INVALID_LENGTH: u8 = 0x03;
pub const ERR_INVALID_CBOR: u8 = 0x12;
pub const ERR_MISSING_PARAMETER: u8 = 0x14;
pub const ERR_CREDENTIAL_EXCLUDED: u8 = 0x19;
pub const ERR_UNSUPPORTED_ALGORITHM: u8 = 0x26;
pub const ERR_OPERATION_DENIED: u8 = 0x27;
pub const ERR_KEEPALIVE_CANCEL: u8 = 0x2D;
pub const ERR_NO_CREDENTIALS: u8 = 0x2E;
pub const ERR_NOT_ALLOWED: u8 = 0x30;
pub const ERR_OTHER: u8 = 0x7F;

pub const CMD_MAKE_CREDENTIAL: u8 = 0x01;
pub const CMD_GET_ASSERTION: u8 = 0x02;
pub const CMD_GET_INFO: u8 = 0x04;
pub const CMD_RESET: u8 = 0x07;
pub const CMD_GET_NEXT_ASSERTION: u8 = 0x08;

pub const UP: u8 = 0x01;
pub const UV: u8 = 0x04;
pub const AT: u8 = 0x40;

// ----------------------------------------------------------------- CBOR
// Juste ce que CTAP2 emploie. L'encodage est CANONIQUE (clés triées par
// longueur puis octets), comme CTAP2 l'exige.

#[derive(Clone, Debug, PartialEq)]
pub enum Cbor {
    Entier(i128),
    Octets(Vec<u8>),
    Texte(String),
    Liste(Vec<Cbor>),
    Table(Vec<(Cbor, Cbor)>),
    Bool(bool),
    Rien,
}

impl From<i64> for Cbor {
    fn from(n: i64) -> Self {
        Cbor::Entier(n as i128)
    }
}
impl From<&str> for Cbor {
    fn from(t: &str) -> Self {
        Cbor::Texte(t.into())
    }
}
impl From<Vec<u8>> for Cbor {
    fn from(o: Vec<u8>) -> Self {
        Cbor::Octets(o)
    }
}
impl From<bool> for Cbor {
    fn from(b: bool) -> Self {
        Cbor::Bool(b)
    }
}

/// Une table CBOR, écrite simplement : `table(vec![(1.into(), …)])`.
pub fn table(paires: Vec<(Cbor, Cbor)>) -> Cbor {
    Cbor::Table(paires)
}

impl Cbor {
    pub fn get(&self, cle: &Cbor) -> Option<&Cbor> {
        match self {
            Cbor::Table(p) => p.iter().find(|(k, _)| k == cle).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn n(&self, cle: i64) -> Option<&Cbor> {
        self.get(&Cbor::Entier(cle as i128))
    }
    pub fn t(&self, cle: &str) -> Option<&Cbor> {
        self.get(&Cbor::Texte(cle.into()))
    }
    pub fn texte(&self) -> Option<&str> {
        match self {
            Cbor::Texte(t) => Some(t),
            _ => None,
        }
    }
    pub fn octets(&self) -> Option<&[u8]> {
        match self {
            Cbor::Octets(o) => Some(o),
            _ => None,
        }
    }
    pub fn entier(&self) -> Option<i128> {
        match self {
            Cbor::Entier(n) => Some(*n),
            _ => None,
        }
    }
    pub fn booleen(&self) -> Option<bool> {
        match self {
            Cbor::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn liste(&self) -> &[Cbor] {
        match self {
            Cbor::Liste(l) => l,
            _ => &[],
        }
    }
}

fn tete(majeur: u8, n: u64) -> Vec<u8> {
    let m = majeur << 5;
    if n < 24 {
        vec![m | n as u8]
    } else if n < 0x100 {
        vec![m | 24, n as u8]
    } else if n < 0x10000 {
        let mut v = vec![m | 25];
        v.extend((n as u16).to_be_bytes());
        v
    } else if n < 0x1_0000_0000 {
        let mut v = vec![m | 26];
        v.extend((n as u32).to_be_bytes());
        v
    } else {
        let mut v = vec![m | 27];
        v.extend(n.to_be_bytes());
        v
    }
}

pub fn cbor(v: &Cbor) -> Vec<u8> {
    match v {
        Cbor::Bool(true) => vec![0xf5],
        Cbor::Bool(false) => vec![0xf4],
        Cbor::Rien => vec![0xf6],
        Cbor::Entier(n) if *n >= 0 => tete(0, *n as u64),
        Cbor::Entier(n) => tete(1, (-1 - *n) as u64),
        Cbor::Octets(o) => [tete(2, o.len() as u64), o.clone()].concat(),
        Cbor::Texte(t) => [tete(3, t.len() as u64), t.as_bytes().to_vec()].concat(),
        Cbor::Liste(l) => {
            let mut s = tete(4, l.len() as u64);
            for x in l {
                s.extend(cbor(x));
            }
            s
        }
        Cbor::Table(p) => {
            let mut paires: Vec<(Vec<u8>, Vec<u8>)> = p.iter().map(|(k, v)| (cbor(k), cbor(v))).collect();
            paires.sort_by(|a, b| a.0.len().cmp(&b.0.len()).then(a.0.cmp(&b.0)));
            let mut s = tete(5, paires.len() as u64);
            for (k, v) in paires {
                s.extend(k);
                s.extend(v);
            }
            s
        }
    }
}

/// Lit UNE valeur ; rend (valeur, reste).
pub fn decbor(donnees: &[u8]) -> Result<(Cbor, &[u8]), String> {
    fn lire(d: &[u8], i: usize, profondeur: u32) -> Result<(Cbor, usize), String> {
        if profondeur > 16 {
            return Err("trop imbriqué".into());
        }
        let &premier = d.get(i).ok_or("tronqué")?;
        let (majeur, info) = (premier >> 5, premier & 31);
        let mut i = i + 1;
        let n: u64 = match info {
            0..=23 => info as u64,
            24..=27 => {
                let taille = 1usize << (info - 24);
                let o = d.get(i..i + taille).ok_or("tronqué")?;
                i += taille;
                o.iter().fold(0u64, |n, b| n << 8 | *b as u64)
            }
            _ => return Err("longueur indéfinie refusée".into()),
        };
        match majeur {
            0 => Ok((Cbor::Entier(n as i128), i)),
            1 => Ok((Cbor::Entier(-1 - n as i128), i)),
            2 | 3 => {
                let fin = i.checked_add(n as usize).filter(|f| *f <= d.len()).ok_or("tronqué")?;
                let brut = d[i..fin].to_vec();
                if majeur == 2 {
                    Ok((Cbor::Octets(brut), fin))
                } else {
                    Ok((Cbor::Texte(String::from_utf8(brut).map_err(|_| "texte illisible")?), fin))
                }
            }
            4 => {
                let mut l = Vec::new();
                for _ in 0..n.min(4096) {
                    let (v, j) = lire(d, i, profondeur + 1)?;
                    l.push(v);
                    i = j;
                }
                Ok((Cbor::Liste(l), i))
            }
            5 => {
                let mut t = Vec::new();
                for _ in 0..n.min(4096) {
                    let (k, j) = lire(d, i, profondeur + 1)?;
                    let (v, j) = lire(d, j, profondeur + 1)?;
                    t.push((k, v));
                    i = j;
                }
                Ok((Cbor::Table(t), i))
            }
            6 => lire(d, i, profondeur + 1), // étiquette : ignorée, la valeur suit
            7 => match info {
                20 => Ok((Cbor::Bool(false), i)),
                21 => Ok((Cbor::Bool(true), i)),
                22 | 23 => Ok((Cbor::Rien, i)),
                _ => Err("valeur inconnue".into()),
            },
            _ => Err("valeur inconnue".into()),
        }
    }
    let (v, fin) = lire(donnees, 0, 0)?;
    Ok((v, &donnees[fin..]))
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// base64url, sans « = ».
pub fn b64(o: &[u8]) -> String {
    let mut s = String::new();
    for c in o.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for j in 0..=c.len() {
            s.push(B64[(n >> (18 - 6 * j)) as usize & 63] as char);
        }
    }
    s
}

/// base64 ordinaire, avec « = » (les images du protocole MCP).
pub fn b64_standard(o: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(o.len().div_ceil(3) * 4);
    for c in o.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for j in 0..4 {
            s.push(if j <= c.len() { T[(n >> (18 - 6 * j)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

pub fn deb64(t: &str) -> Option<Vec<u8>> {
    let mut bits = 0u32;
    let mut n = 0;
    let mut sortie = Vec::new();
    for c in t.trim_end_matches('=').bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            sortie.push((bits >> n) as u8);
        }
    }
    Some(sortie)
}

fn hex(o: &[u8]) -> String {
    o.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn dehex(t: &str) -> Option<Vec<u8>> {
    (t.len().is_multiple_of(2) && t.is_ascii()).then(|| (0..t.len()).step_by(2).map(|i| u8::from_str_radix(&t[i..i + 2], 16).ok()).collect()).flatten()
}

// ----------------------------------------------------------------- le magasin

pub fn fichier() -> PathBuf {
    crate::commun::maison().join(".local/share/grenos/cles-acces.json")
}

/// Le magasin, tel quel (les champs inconnus sont gardés).
pub fn lire_magasin(chemin: &Path) -> Json {
    let mut m: Json = serde_json::from_str(&crate::commun::lire(chemin)).unwrap_or_else(|_| json!({}));
    if !m.is_object() {
        m = json!({});
    }
    for cle in ["cles", "telephone"] {
        if !m[cle].is_array() {
            m[cle] = json!([]);
        }
    }
    m
}

/// Écrit le magasin, sans JAMAIS effacer des clés qu'on n'a pas su lire.
///
/// 23 décembre. Un magasin abîmé (disque plein, coupure) se lisait comme un
/// magasin vide : la première connexion suivante écrivait par-dessus, et
/// toutes les clés d'accès étaient perdues, y compris celles qu'on aurait pu
/// récupérer. Il est mis de côté d'abord.
pub fn ecrire_magasin(m: &Json, chemin: &Path) -> std::io::Result<()> {
    let voisin = |suffixe: &str| {
        let mut n = chemin.as_os_str().to_owned();
        n.push(suffixe);
        PathBuf::from(n)
    };
    match std::fs::read(chemin) {
        Ok(o) if !o.is_empty() && !serde_json::from_slice::<Json>(&o).is_ok_and(|j| j.is_object()) => {
            // Le premier mis de côté est le bon : on ne le remplace pas.
            if !voisin(".illisible").exists() {
                std::fs::rename(chemin, voisin(".illisible"))?;
            }
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        // Présent, mais illisible à cet instant : on n'écrit rien dessus.
        Err(e) => return Err(e),
    }
    let neuf = voisin(".neuf");
    crate::commun::ecrire(&neuf, &serde_json::to_string_pretty(m).unwrap_or_default(), 0o600)?;
    // Sur le disque AVANT de remplacer l'ancien : sinon une coupure peut
    // laisser un fichier vide sous le bon nom.
    std::fs::File::open(&neuf)?.sync_all()?;
    std::fs::rename(&neuf, chemin)
}

fn cles(m: &Json) -> Vec<Json> {
    m["cles"].as_array().cloned().unwrap_or_default()
}

/// Ce que montre Réglages : jamais la clé privée.
pub fn liste_publique(chemin: &Path) -> Json {
    Json::Array(cles(&lire_magasin(chemin)).iter().map(|c| json!({
        "id": c["id"], "site": c["site"],
        "nom": c["utilisateur"]["nom"].as_str().unwrap_or(""),
        "affiche": c["utilisateur"]["affiche"].as_str().unwrap_or(""),
        "cree": c["cree"].as_str().unwrap_or(""), "utilise": c["utilise"].as_str().unwrap_or(""),
    })).collect())
}

pub fn oublier(identifiant: &str, chemin: &Path) -> bool {
    let mut m = lire_magasin(chemin);
    let avant = cles(&m).len();
    let restent: Vec<Json> = cles(&m).into_iter().filter(|c| c["id"] != identifiant).collect();
    let change = restent.len() != avant;
    m["cles"] = Json::Array(restent);
    let _ = ecrire_magasin(&m, chemin);
    change
}

pub fn retenir_telephone(identifiant: &[u8], site: &str, chemin: &Path) {
    let mut m = lire_magasin(chemin);
    let id = b64(identifiant);
    let mut tel = m["telephone"].as_array().cloned().unwrap_or_default();
    if !tel.iter().any(|t| t["id"] == id.as_str() && t["site"] == site) {
        tel.push(json!({"id": id, "site": site}));
        let debut = tel.len().saturating_sub(500);
        m["telephone"] = Json::Array(tel[debut..].to_vec());
        let _ = ecrire_magasin(&m, chemin);
    }
}

// ----------------------------------------------------------------- CTAP2

pub fn maintenant() -> String {
    // SAFETY: time et localtime_r n'écrivent que dans `tm`, qui nous appartient.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
    }
}

fn cle_cose(cle: &SigningKey) -> Cbor {
    let point = cle.verifying_key().to_sec1_point(false);
    table(vec![
        (1.into(), 2.into()),
        (3.into(), (-7).into()),
        ((-1).into(), 1.into()),
        ((-2).into(), point.x().map(|x| x.to_vec()).unwrap_or_default().into()),
        ((-3).into(), point.y().map(|y| y.to_vec()).unwrap_or_default().into()),
    ])
}

pub fn donnees_auth(site: &str, drapeaux: u8, attestee: &[u8]) -> Vec<u8> {
    let mut a = Sha256::digest(site.as_bytes()).to_vec();
    a.push(drapeaux);
    a.extend(0u32.to_be_bytes());
    a.extend_from_slice(attestee);
    a
}

pub fn info() -> (u8, Vec<u8>) {
    (OK, cbor(&table(vec![
        (1.into(), Cbor::Liste(vec!["FIDO_2_0".into()])),
        (3.into(), AAGUID.to_vec().into()),
        (4.into(), table(vec![("rk".into(), true.into()), ("up".into(), true.into()), ("uv".into(), true.into()), ("plat".into(), false.into())])),
        (5.into(), 4096.into()),
        (9.into(), Cbor::Liste(vec!["usb".into()])),
        (10.into(), Cbor::Liste(vec![table(vec![("alg".into(), (-7).into()), ("type".into(), "public-key".into())])])),
    ])))
}

/// Une demande lue et vérifiée, ce que la fenêtre doit montrer.
#[derive(Clone, Debug)]
pub struct Demande {
    pub creation: bool,
    pub site: String,
    pub nom_site: String,
    pub hachage: Vec<u8>,
    /// L'utilisateur d'une création : id, name, displayName.
    pub utilisateur: Cbor,
    pub up: bool,
    pub uv: bool,
    pub ids: Vec<Vec<u8>>,
}

/// `message` = l'octet de commande + le CBOR. Rend une Demande, ou un code.
pub fn lire_demande(message: &[u8]) -> Result<Demande, u8> {
    let (&commande, reste) = message.split_first().ok_or(ERR_INVALID_LENGTH)?;
    let (t, _) = decbor(reste).map_err(|_| ERR_INVALID_CBOR)?;
    if !matches!(t, Cbor::Table(_)) {
        return Err(ERR_INVALID_CBOR);
    }
    let liste_ids = |l: Option<&Cbor>| l.map(|l| l.liste().iter().filter_map(|d| d.t("id").and_then(Cbor::octets).map(<[u8]>::to_vec)).collect()).unwrap_or_default();
    if commande == CMD_MAKE_CREDENTIAL {
        let rp = t.n(2).cloned().unwrap_or(Cbor::Table(vec![]));
        let site = rp.t("id").and_then(Cbor::texte).unwrap_or("").to_string();
        let nom_site = rp.t("name").and_then(Cbor::texte).filter(|n| !n.is_empty()).unwrap_or(&site).to_string();
        let utilisateur = t.n(3).cloned().unwrap_or(Cbor::Table(vec![]));
        let hachage = t.n(1).and_then(Cbor::octets).map(<[u8]>::to_vec);
        let (Some(hachage), false, true) = (hachage, site.is_empty(), utilisateur.t("id").and_then(Cbor::octets).is_some()) else {
            return Err(ERR_MISSING_PARAMETER);
        };
        let es256 = t.n(4).map(|l| l.liste().iter().any(|p| p.t("alg").and_then(Cbor::entier) == Some(-7) && p.t("type").and_then(Cbor::texte) == Some("public-key"))).unwrap_or(false);
        if !es256 {
            return Err(ERR_UNSUPPORTED_ALGORITHM);
        }
        let uv = t.n(7).and_then(|o| o.t("uv")).and_then(Cbor::booleen).unwrap_or(false);
        return Ok(Demande { creation: true, site, nom_site, hachage, utilisateur, up: true, uv, ids: liste_ids(t.n(5)) });
    }
    let site = t.n(1).and_then(Cbor::texte).unwrap_or("").to_string();
    let Some(hachage) = t.n(2).and_then(Cbor::octets).map(<[u8]>::to_vec) else { return Err(ERR_MISSING_PARAMETER) };
    if site.is_empty() {
        return Err(ERR_MISSING_PARAMETER);
    }
    let options = t.n(5);
    Ok(Demande {
        creation: false, nom_site: site.clone(), site, hachage, utilisateur: Cbor::Table(vec![]),
        up: options.and_then(|o| o.t("up")).and_then(Cbor::booleen).unwrap_or(true),
        uv: options.and_then(|o| o.t("uv")).and_then(Cbor::booleen).unwrap_or(false),
        ids: liste_ids(t.n(3)),
    })
}

/// Les clés de ce PC qui conviennent à la demande.
pub fn cles_du_site(d: &Demande, chemin: &Path) -> Vec<Json> {
    let voulus: Vec<String> = d.ids.iter().map(|i| b64(i)).collect();
    cles(&lire_magasin(chemin)).into_iter()
        .filter(|c| c["site"] == d.site.as_str())
        .filter(|c| voulus.is_empty() || voulus.iter().any(|v| c["id"] == v.as_str()))
        .collect()
}

pub fn ids_du_telephone(d: &Demande, chemin: &Path) -> Vec<Vec<u8>> {
    let voulus: Vec<String> = d.ids.iter().map(|i| b64(i)).collect();
    lire_magasin(chemin)["telephone"].as_array().cloned().unwrap_or_default().iter()
        .filter(|t| t["site"] == d.site.as_str() && voulus.iter().any(|v| t["id"] == v.as_str()))
        .filter_map(|t| t["id"].as_str().and_then(deb64)).collect()
}

fn aleatoire(n: usize) -> Vec<u8> {
    let mut o = vec![0u8; n];
    // Sans hasard, une clé serait devinable : plutôt aucune clé.
    getrandom::getrandom(&mut o).expect("hasard du système");
    o
}

/// makeCredential sur ce PC, une fois la personne d'accord.
pub fn creer(d: &Demande, uv: bool, chemin: &Path) -> (u8, Vec<u8>) {
    let privee = SigningKey::generate();
    let identifiant = aleatoire(32);
    let mut attestee = AAGUID.to_vec();
    attestee.extend((identifiant.len() as u16).to_be_bytes());
    attestee.extend(&identifiant);
    attestee.extend(cbor(&cle_cose(&privee)));
    let auth = donnees_auth(&d.site, UP | if uv { UV } else { 0 } | AT, &attestee);
    let u = &d.utilisateur;
    let uid = b64(u.t("id").and_then(Cbor::octets).unwrap_or_default());
    let Ok(der) = privee.to_pkcs8_der() else { return (ERR_OTHER, Vec::new()) };
    let mut m = lire_magasin(chemin);
    // Une seule clé par compte et par site, comme partout : la nouvelle remplace.
    let mut restent: Vec<Json> = cles(&m).into_iter().filter(|c| !(c["site"] == d.site.as_str() && c["utilisateur"]["id"] == uid.as_str())).collect();
    restent.push(json!({
        "id": b64(&identifiant), "site": d.site, "nom_site": d.nom_site,
        "utilisateur": {"id": uid, "nom": u.t("name").and_then(Cbor::texte).unwrap_or(""), "affiche": u.t("displayName").and_then(Cbor::texte).unwrap_or("")},
        "privee": hex(der.as_bytes()), "cree": maintenant(), "utilise": "",
    }));
    m["cles"] = Json::Array(restent);
    if ecrire_magasin(&m, chemin).is_err() {
        return (ERR_OTHER, Vec::new());
    }
    (OK, cbor(&table(vec![(1.into(), "none".into()), (2.into(), auth.into()), (3.into(), Cbor::Table(vec![]))])))
}

/// getAssertion avec une clé de ce PC.
pub fn signer(d: &Demande, cle: &Json, up: bool, uv: bool, chemin: &Path) -> (u8, Vec<u8>) {
    let Some(privee) = cle["privee"].as_str().and_then(dehex).and_then(|o| SigningKey::from_pkcs8_der(&o).ok()) else {
        return (ERR_OTHER, Vec::new());
    };
    let auth = donnees_auth(&d.site, if up { UP } else { 0 } | if uv { UV } else { 0 }, &[]);
    let mut message = auth.clone();
    message.extend(&d.hachage);
    let signature: Signature = privee.sign(&message);
    let id = cle["id"].as_str().and_then(deb64).unwrap_or_default();
    let mut reponse = vec![
        (1.into(), table(vec![("type".into(), "public-key".into()), ("id".into(), id.into())])),
        (2.into(), auth.into()),
        (3.into(), signature.to_der().as_bytes().to_vec().into()),
    ];
    if d.ids.is_empty() {
        let mut u = vec![("id".into(), cle["utilisateur"]["id"].as_str().and_then(deb64).unwrap_or_default().into())];
        if uv {
            for (champ, nom) in [("nom", "name"), ("affiche", "displayName")] {
                if let Some(v) = cle["utilisateur"][champ].as_str().filter(|v| !v.is_empty()) {
                    u.push((nom.into(), v.into()));
                }
            }
        }
        reponse.push((4.into(), table(u)));
    }
    if up {
        let mut m = lire_magasin(chemin);
        if let Some(l) = m["cles"].as_array_mut() {
            for c in l.iter_mut().filter(|c| c["id"] == cle["id"]) {
                c["utilise"] = json!(maintenant());
            }
        }
        let _ = ecrire_magasin(&m, chemin);
    }
    (OK, cbor(&table(reponse)))
}

/// getAssertion SILENCIEUX (up=false) : « connais-tu cet identifiant ? ».
/// Une clé de ce PC : vraie réponse signée, sans présence. Une clé vue sur
/// le téléphone : « oui », avec une signature factice — le navigateur ne la
/// transmet jamais au site, il garde l'identifiant, puis renvoie la vraie
/// demande, qui partira vers le téléphone.
pub fn sonder(d: &Demande, chemin: &Path) -> (u8, Vec<u8>) {
    let locales = if d.ids.is_empty() { Vec::new() } else { cles_du_site(d, chemin) };
    if let Some(c) = locales.first() {
        return signer(d, c, false, false, chemin);
    }
    if let Some(id) = ids_du_telephone(d, chemin).into_iter().next() {
        return (OK, cbor(&table(vec![
            (1.into(), table(vec![("type".into(), "public-key".into()), ("id".into(), id.into())])),
            (2.into(), donnees_auth(&d.site, 0, &[]).into()),
            (3.into(), vec![0x30, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x01].into()),
        ])));
    }
    (ERR_NO_CREDENTIALS, Vec::new())
}

/// Après un passage par le téléphone : noter l'identifiant de la clé.
pub fn retenir_reponse_du_telephone(d: &Demande, statut_et_cbor: &[u8], chemin: &Path) {
    let Some((&OK, corps)) = statut_et_cbor.split_first() else { return };
    let Ok((t, _)) = decbor(corps) else { return };
    let identifiant = if d.creation {
        t.n(2).and_then(Cbor::octets).and_then(|a| {
            let n = u16::from_be_bytes(a.get(53..55)?.try_into().ok()?) as usize;
            a.get(55..55 + n).map(<[u8]>::to_vec)
        })
    } else {
        t.n(1).and_then(|c| c.t("id")).and_then(Cbor::octets).map(<[u8]>::to_vec)
    };
    if let Some(id) = identifiant.filter(|i| !i.is_empty()) {
        retenir_telephone(&id, &d.site, chemin);
    }
}

#[cfg(test)]
mod essais {
    use super::*;
    use p256::ecdsa::signature::Verifier;
    use p256::ecdsa::VerifyingKey;

    #[test]
    fn un_magasin_abime_est_mis_de_cote() {
        let d = std::env::temp_dir().join(format!("grenos-magasin-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("cles-acces.json");
        let abime = r#"{"cles": [{"id": "abc", "site": "exemple.org", "privee": "00"#;
        std::fs::write(&f, abime).unwrap();
        retenir_telephone(b"x", "exemple.org", &f);
        assert_eq!(crate::commun::lire(d.join("cles-acces.json.illisible")), abime, "rien n'est perdu");
        assert_eq!(lire_magasin(&f)["telephone"].as_array().unwrap().len(), 1);
        // Sain : pas de copie de plus, et ce qu'il contenait reste.
        retenir_telephone(b"y", "exemple.org", &f);
        assert_eq!(lire_magasin(&f)["telephone"].as_array().unwrap().len(), 2);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        assert_eq!(dehex("é0"), None, "pas du texte hexadécimal");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Une clé d'accès enregistrée avant le 23 décembre (p256 0.13, clé
    /// d'essai 0x42 répété) s'ouvre toujours : sinon chacun perdrait les
    /// siennes à la mise à jour.
    #[test]
    fn les_cles_deja_enregistrees_se_lisent() {
        let der = "308187020100301306072a8648ce3d020106082a8648ce3d030107046d306b02010104204242424242424242424242424242424242424242424242424242424242424242a144034200043ad3861a95621392516bb593ef05583ed2e5866f5cb6260a3017237fd89b90afd0961c7e37075a6791a39c61f56295b02b6d26567b615e60aa41ee1c8e83388d";
        let point = "043ad3861a95621392516bb593ef05583ed2e5866f5cb6260a3017237fd89b90afd0961c7e37075a6791a39c61f56295b02b6d26567b615e60aa41ee1c8e83388d";
        let cle = SigningKey::from_pkcs8_der(&dehex(der).unwrap()).unwrap();
        assert_eq!(cle.verifying_key().to_sec1_point(false).as_bytes(), dehex(point).unwrap());
        assert_eq!(cle.to_pkcs8_der().unwrap().as_bytes(), dehex(der).unwrap(), "et s'écrit à l'identique");
    }

    #[test]
    fn le_cbor() {
        let v = table(vec![(1.into(), b"a".to_vec().into()), ((-2).into(), Cbor::Liste(vec![true.into(), "é".into()])), ("rk".into(), false.into())]);
        let code = cbor(&v);
        let (relu, reste) = decbor(&code).unwrap();
        assert!(reste.is_empty());
        assert_eq!(cbor(&relu), cbor(&v));
        assert_eq!(cbor(&table(vec![(3.into(), 1.into()), (1.into(), 2.into()), ((-1).into(), 3.into())])), [0xa3, 0x01, 0x02, 0x03, 0x01, 0x20, 0x03]);
        assert!(decbor(&[0x02, 0xff]).is_err() || decbor(&[0xff]).is_err());
        assert_eq!(b64(b"\xfb\xff"), "-_8");
        assert_eq!(deb64("-_8").unwrap(), b"\xfb\xff");
        assert_eq!(&AAGUID, &[0x67, 0x72, 0x65, 0x6e, 0x4f, 0x53, 0x20, 0x61, 0x63, 0x63, 0x65, 0x73, 0x73, 0x2d, 0x6b, 0x31]);
    }

    #[test]
    fn creer_signer_sonder_oublier() {
        let d = std::env::temp_dir().join(format!("grenos-cles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let chemin = d.join("cles.json");
        let hachage = Sha256::digest(b"client").to_vec();
        let mut mc = vec![CMD_MAKE_CREDENTIAL];
        mc.extend(cbor(&table(vec![
            (1.into(), hachage.clone().into()),
            (2.into(), table(vec![("id".into(), "exemple.org".into()), ("name".into(), "Exemple".into())])),
            (3.into(), table(vec![("id".into(), vec![1u8, 2].into()), ("name".into(), "lea".into()), ("displayName".into(), "Léa".into())])),
            (4.into(), Cbor::Liste(vec![table(vec![("alg".into(), (-7).into()), ("type".into(), "public-key".into())])])),
            (7.into(), table(vec![("rk".into(), true.into())])),
        ])));
        let demande = lire_demande(&mc).unwrap();
        assert!(demande.creation);
        let (statut, corps) = creer(&demande, true, &chemin);
        assert_eq!(statut, OK);
        let (t, _) = decbor(&corps).unwrap();
        let auth = t.n(2).and_then(Cbor::octets).unwrap().to_vec();
        assert_eq!(&auth[..32], Sha256::digest(b"exemple.org").as_slice());
        assert_eq!(auth[32], UP | UV | AT);
        let n = u16::from_be_bytes([auth[53], auth[54]]) as usize;
        let identifiant = auth[55..55 + n].to_vec();
        let (cose, _) = decbor(&auth[55 + n..]).unwrap();
        let mut point = vec![4u8];
        point.extend(cose.n(-2).and_then(Cbor::octets).unwrap());
        point.extend(cose.n(-3).and_then(Cbor::octets).unwrap());
        let publique = VerifyingKey::from_sec1_bytes(&point).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&chemin).unwrap().permissions().mode() & 0o777, 0o600);

        let mut ga = vec![CMD_GET_ASSERTION];
        ga.extend(cbor(&table(vec![(1.into(), "exemple.org".into()), (2.into(), hachage.clone().into())])));
        let ga = lire_demande(&ga).unwrap();
        let trouvees = cles_du_site(&ga, &chemin);
        assert_eq!(trouvees.len(), 1);
        let (_, corps) = signer(&ga, &trouvees[0], true, true, &chemin);
        let (t, _) = decbor(&corps).unwrap();
        let mut message = t.n(2).and_then(Cbor::octets).unwrap().to_vec();
        message.extend(&hachage);
        let sig = Signature::from_der(t.n(3).and_then(Cbor::octets).unwrap()).unwrap();
        publique.verify(&message, &sig).unwrap();
        assert_eq!(t.n(4).and_then(|u| u.t("name")).and_then(Cbor::texte), Some("lea"));
        assert_eq!(t.n(1).and_then(|c| c.t("id")).and_then(Cbor::octets), Some(identifiant.as_slice()));

        let sonde = |id: Vec<u8>, site: &str| {
            let mut s = vec![CMD_GET_ASSERTION];
            s.extend(cbor(&table(vec![(1.into(), site.into()), (2.into(), hachage.clone().into()),
                (3.into(), Cbor::Liste(vec![table(vec![("type".into(), "public-key".into()), ("id".into(), id.into())])])),
                (5.into(), table(vec![("up".into(), false.into())]))])));
            lire_demande(&s).unwrap()
        };
        let s = sonde(identifiant.clone(), "exemple.org");
        assert!(!s.up && sonder(&s, &chemin).0 == OK);
        assert_eq!(sonder(&sonde(b"tel".to_vec(), "exemple.org"), &chemin).0, ERR_NO_CREDENTIALS);
        retenir_telephone(b"tel", "exemple.org", &chemin);
        assert_eq!(sonder(&sonde(b"tel".to_vec(), "exemple.org"), &chemin).0, OK);
        assert_eq!(sonder(&sonde(b"tel".to_vec(), "autre.org"), &chemin).0, ERR_NO_CREDENTIALS);

        let publiques = liste_publique(&chemin);
        assert!(publiques[0].get("privee").is_none());
        assert!(oublier(publiques[0]["id"].as_str().unwrap(), &chemin));
        assert_eq!(liste_publique(&chemin), json!([]));

        let mut incomplet = vec![CMD_MAKE_CREDENTIAL];
        incomplet.extend(cbor(&table(vec![(1.into(), hachage.into())])));
        assert_eq!(lire_demande(&incomplet).unwrap_err(), ERR_MISSING_PARAMETER);
        assert_eq!(lire_demande(&[0x02, 0xff]).unwrap_err(), ERR_INVALID_CBOR);
        let _ = std::fs::remove_dir_all(d);
    }
}
