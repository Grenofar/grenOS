//! Un petit HTTP/1.1 : une requête par connexion, le corps lu en flux.
//!
//! Le téléphone envoie des vidéos de plusieurs gigaoctets : le corps n'est
//! jamais chargé d'un bloc, il passe du réseau au fichier (`Corps` est un
//! `Read`). Les deux façons d'annoncer un corps sont comprises : sa longueur
//! (Content-Length) et les morceaux (Transfer-Encoding: chunked).

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};

/// Ce qui porte la connexion : TCP nu ou TLS.
pub trait Flux: Read + Write + Send {}
impl<T: Read + Write + Send> Flux for T {}

pub type Lecteur = BufReader<Box<dyn Flux>>;

#[derive(Debug, Clone, Default)]
pub struct Requete {
    pub methode: String,
    pub chemin: String,
    pub query: HashMap<String, String>,
    pub entetes: HashMap<String, String>,
    /// L'adresse IPv4 (ou IPv6) de l'appareil qui parle.
    pub ip: String,
    /// Vrai si la connexion est chiffrée.
    pub tls: bool,
}

fn invalide(texte: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, texte.to_string())
}

fn ligne(lecteur: &mut impl BufRead) -> io::Result<String> {
    let mut octets = Vec::new();
    let n = lecteur.by_ref().take(16 * 1024).read_until(b'\n', &mut octets)?;
    if n == 0 {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "connexion fermée"));
    }
    if !octets.ends_with(b"\n") {
        return Err(invalide("ligne trop longue"));
    }
    while matches!(octets.last(), Some(b'\n' | b'\r')) {
        octets.pop();
    }
    Ok(String::from_utf8_lossy(&octets).into_owned())
}

/// Décode « %C3%A9 » et « + » d'une requête.
pub fn decoder(texte: &str) -> String {
    let o = texte.as_bytes();
    let mut sortie = Vec::with_capacity(o.len());
    let mut i = 0;
    while i < o.len() {
        match o[i] {
            b'+' => sortie.push(b' '),
            b'%' if i + 2 < o.len() => {
                let hex = |c: u8| (c as char).to_digit(16);
                match (hex(o[i + 1]), hex(o[i + 2])) {
                    (Some(a), Some(b)) => {
                        sortie.push((a * 16 + b) as u8);
                        i += 2;
                    }
                    _ => sortie.push(b'%'),
                }
            }
            c => sortie.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&sortie).into_owned()
}

/// La ligne de requête et les en-têtes.
pub fn lire_tete(lecteur: &mut impl BufRead, ip: String, tls: bool) -> io::Result<Requete> {
    let premiere = ligne(lecteur)?;
    let mut parts = premiere.split_whitespace();
    let methode = parts.next().ok_or_else(|| invalide("requête vide"))?.to_ascii_uppercase();
    let cible = parts.next().ok_or_else(|| invalide("pas de chemin"))?.to_string();
    let mut entetes = HashMap::new();
    loop {
        let l = ligne(lecteur)?;
        if l.is_empty() {
            break;
        }
        if let Some((cle, valeur)) = l.split_once(':') {
            entetes.insert(cle.trim().to_ascii_lowercase(), valeur.trim().to_string());
        }
        if entetes.len() > 100 {
            return Err(invalide("trop d'en-têtes"));
        }
    }
    let (chemin, requete) = cible.split_once('?').unwrap_or((&cible, ""));
    let mut query = HashMap::new();
    for paire in requete.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = paire.split_once('=').unwrap_or((paire, ""));
        query.insert(decoder(k), decoder(v));
    }
    Ok(Requete { methode, chemin: decoder(chemin), query, entetes, ip, tls })
}

/// Le corps d'une requête, à lire comme un fichier.
pub struct Corps<'a, R: BufRead> {
    lecteur: &'a mut R,
    restant: u64,
    morceaux: bool,
    reste_morceau: u64,
    fini: bool,
}

impl<'a, R: BufRead> Corps<'a, R> {
    pub fn new(lecteur: &'a mut R, requete: &Requete) -> Self {
        let morceaux = requete.entetes.get("transfer-encoding").is_some_and(|t| t.to_ascii_lowercase().contains("chunked"));
        let restant = requete.entetes.get("content-length").and_then(|l| l.parse().ok()).unwrap_or(0);
        Corps { lecteur, restant, morceaux, reste_morceau: 0, fini: !morceaux && restant == 0 }
    }

    /// Tout le corps, pour un petit JSON.
    pub fn tout(mut self, limite: usize) -> io::Result<Vec<u8>> {
        let mut v = Vec::new();
        self.by_ref().take(limite as u64 + 1).read_to_end(&mut v)?;
        if v.len() > limite {
            return Err(invalide("corps trop grand"));
        }
        Ok(v)
    }
}

impl<R: BufRead> Read for Corps<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.fini || buf.is_empty() {
            return Ok(0);
        }
        if self.morceaux {
            if self.reste_morceau == 0 {
                let l = ligne(self.lecteur)?;
                let hex = l.split(';').next().unwrap_or("").trim();
                let taille = u64::from_str_radix(hex, 16).map_err(|_| invalide("morceau illisible"))?;
                if taille == 0 {
                    while !ligne(self.lecteur)?.is_empty() {}
                    self.fini = true;
                    return Ok(0);
                }
                self.reste_morceau = taille;
            }
            let max = buf.len().min(self.reste_morceau as usize);
            let n = self.lecteur.read(&mut buf[..max])?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "morceau coupé"));
            }
            self.reste_morceau -= n as u64;
            if self.reste_morceau == 0 {
                ligne(self.lecteur)?;
            }
            return Ok(n);
        }
        let max = buf.len().min(self.restant.min(usize::MAX as u64) as usize);
        let n = self.lecteur.read(&mut buf[..max])?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "corps coupé"));
        }
        self.restant -= n as u64;
        if self.restant == 0 {
            self.fini = true;
        }
        Ok(n)
    }
}

pub fn raison(code: u16) -> &'static str {
    match code {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

/// Une réponse entière.
pub fn repondre(flux: &mut dyn Write, code: u16, type_: &str, corps: &[u8]) -> io::Result<()> {
    let mut tete = format!("HTTP/1.1 {code} {}\r\n", raison(code));
    if !corps.is_empty() {
        tete += &format!("Content-Type: {type_}\r\n");
    }
    tete += &format!("Content-Length: {}\r\nConnection: close\r\n\r\n", corps.len());
    flux.write_all(tete.as_bytes())?;
    flux.write_all(corps)?;
    flux.flush()
}

pub fn json(flux: &mut dyn Write, code: u16, valeur: &serde_json::Value) -> io::Result<()> {
    repondre(flux, code, "application/json", valeur.to_string().as_bytes())
}

/// Une réponse qui arrive au fil de l'eau : une ligne JSON par événement.
pub struct Morceaux<'a> {
    flux: &'a mut dyn Write,
}

impl<'a> Morceaux<'a> {
    pub fn commencer(flux: &'a mut dyn Write) -> io::Result<Self> {
        flux.write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nTransfer-Encoding: chunked\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
        )?;
        flux.flush()?;
        Ok(Morceaux { flux })
    }

    pub fn ligne(&mut self, valeur: &serde_json::Value) -> io::Result<()> {
        let mut texte = valeur.to_string();
        texte.push('\n');
        write!(self.flux, "{:x}\r\n", texte.len())?;
        self.flux.write_all(texte.as_bytes())?;
        self.flux.write_all(b"\r\n")?;
        self.flux.flush()
    }

    pub fn finir(self) -> io::Result<()> {
        self.flux.write_all(b"0\r\n\r\n")?;
        self.flux.flush()
    }
}

#[cfg(test)]
mod essais {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn tete_et_requete() {
        let brut = b"POST /api/localsend/v2/upload?sessionId=a%20b&fileId=1&token=t HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nhello";
        let mut l = BufReader::new(Cursor::new(&brut[..]));
        let r = lire_tete(&mut l, "10.0.0.2".into(), false).unwrap();
        assert_eq!(r.methode, "POST");
        assert_eq!(r.chemin, "/api/localsend/v2/upload");
        assert_eq!(r.query["sessionId"], "a b");
        assert_eq!(r.query["token"], "t");
        let corps = Corps::new(&mut l, &r).tout(100).unwrap();
        assert_eq!(corps, b"hello");
    }

    #[test]
    fn corps_en_morceaux() {
        let brut = b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n4;x=y\r\ndefg\r\n0\r\n\r\n";
        let mut l = BufReader::new(Cursor::new(&brut[..]));
        let r = lire_tete(&mut l, String::new(), false).unwrap();
        let corps = Corps::new(&mut l, &r).tout(100).unwrap();
        assert_eq!(corps, b"abcdefg");
    }

    #[test]
    fn corps_trop_grand() {
        let brut = b"POST / HTTP/1.1\r\nContent-Length: 10\r\n\r\n0123456789";
        let mut l = BufReader::new(Cursor::new(&brut[..]));
        let r = lire_tete(&mut l, String::new(), false).unwrap();
        assert!(Corps::new(&mut l, &r).tout(4).is_err());
    }

    #[test]
    fn decodage() {
        assert_eq!(decoder("caf%C3%A9+cr%C3%A8me"), "café crème");
        assert_eq!(decoder("100%"), "100%");
    }
}
