//! Une clé d'accès du TÉLÉPHONE, par un QR code : le transport « hybride »
//! (en Rust le 10 décembre ; c'était hybride.py).
//!
//! C'est ce que fait Windows quand on choisit « iPhone, iPad ou appareil
//! Android » : un QR code s'affiche, le téléphone le lit avec son appareil
//! photo, prouve qu'il est à côté par le Bluetooth, et la demande du site passe
//! par un relais chiffré (le serveur de tunnel de Google ou d'Apple). Le
//! téléphone garde sa clé ; le PC ne voit passer que la réponse signée.
//!
//! Le protocole est celui de FIDO (CTAP 2.2, « hybrid », alias caBLE v2),
//! écrit d'après le code de Chromium (device/fido/cable/) :
//!
//!   1. QR : « FIDO:/ » + des chiffres qui portent un petit CBOR (notre clé
//!      publique d'identité, un secret de 16 octets, le genre de demande).
//!   2. Bluetooth : le téléphone annonce 20 octets chiffrés avec une clé tirée
//!      du secret. Les déchiffrer donne le serveur de tunnel et la « route ».
//!   3. Tunnel : wss://<serveur>/cable/connect/<route>/<id de tunnel>, puis
//!      une poignée de main Noise (KNpsk0, P-256, AES-GCM, SHA-256).
//!   4. La demande CTAP2 du navigateur part telle quelle ; la réponse revient.
//!
//! Ce module ne dessine rien et n'ouvre aucune connexion : la fenêtre
//! (grenos-cles-acces-fenetre) affiche le QR, écoute le Bluetooth, ouvre la
//! connexion TLS et la confie à `Session::transmettre`.

use std::io::{Read, Write};

use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use hmac::{Hmac, Mac};
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use sha2::{Digest, Sha256};

use crate::cles_acces::{cbor, decbor, table, Cbor};

pub const UUID_FIDO: &str = "0000fff9-0000-1000-8000-00805f9b34fb";
pub const UUID_GOOGLE: &str = "0000fde2-0000-1000-8000-00805f9b34fb";
pub const DOMAINES: [&str; 2] = ["cable.ua5v.com", "cable.auth.com"];

const EID_KEY: u32 = 1;
const TUNNEL_ID: u32 = 2;
const PSK: u32 = 3;

pub fn hasard<const N: usize>() -> [u8; N] {
    let mut o = [0u8; N];
    getrandom::getrandom(&mut o).expect("hasard du système");
    o
}

pub fn deriver(secret: &[u8], sel: &[u8], but: u32, longueur: usize) -> Vec<u8> {
    let h = hkdf::Hkdf::<Sha256>::new(if sel.is_empty() { None } else { Some(sel) }, secret);
    let mut sortie = vec![0u8; longueur];
    h.expand(&but.to_le_bytes(), &mut sortie).expect("longueur HKDF");
    sortie
}

fn hmac_sha256(cle: &[u8], donnees: &[u8]) -> [u8; 32] {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(cle).expect("toute clé convient");
    m.update(donnees);
    m.finalize().into_bytes().into()
}

// ---- Le QR code -----------------------------------------------------------------

const LARGEURS: [usize; 7] = [0, 3, 5, 8, 10, 13, 15];

fn petit_boutiste(o: &[u8]) -> u64 {
    o.iter().rev().fold(0u64, |v, &x| v << 8 | x as u64)
}

pub fn en_chiffres(octets: &[u8]) -> String {
    let mut sortie = String::new();
    let mut reste = octets;
    while reste.len() >= 7 {
        sortie.push_str(&format!("{:017}", petit_boutiste(&reste[..7])));
        reste = &reste[7..];
    }
    if !reste.is_empty() {
        sortie.push_str(&format!("{:0w$}", petit_boutiste(reste), w = LARGEURS[reste.len()]));
    }
    sortie
}

pub fn depuis_chiffres(texte: &str) -> Option<Vec<u8>> {
    let mut sortie = Vec::new();
    let mut reste = texte;
    while reste.len() >= 17 {
        sortie.extend_from_slice(&reste[..17].parse::<u64>().ok()?.to_le_bytes()[..7]);
        reste = &reste[17..];
    }
    if !reste.is_empty() {
        let n = LARGEURS.iter().position(|&l| l == reste.len())?;
        sortie.extend_from_slice(&reste.parse::<u64>().ok()?.to_le_bytes()[..n]);
    }
    Some(sortie)
}

fn point(cle: &PublicKey, compresse: bool) -> Vec<u8> {
    cle.to_encoded_point(compresse).as_bytes().to_vec()
}

// ---- Le Bluetooth ---------------------------------------------------------------

/// Une annonce reconnue : l'eid en clair, la route, le serveur de tunnel.
#[derive(Clone, Debug, PartialEq)]
pub struct Annonce {
    pub clair: [u8; 16],
    pub route: [u8; 3],
    pub hote: String,
}

/// Les 20 octets annoncés par le téléphone, s'ils sont pour nous.
pub fn lire_annonce(cle_eid: &[u8], annonce: &[u8]) -> Option<Annonce> {
    if annonce.len() != 20 || cle_eid.len() != 64 {
        return None;
    }
    let (chiffre, etiquette) = annonce.split_at(16);
    if hmac_sha256(&cle_eid[32..], chiffre)[..4] != *etiquette {
        return None;
    }
    let aes = aes::Aes256::new_from_slice(&cle_eid[..32]).ok()?;
    let mut bloc = aes::Block::clone_from_slice(chiffre);
    aes.decrypt_block(&mut bloc);
    let clair: [u8; 16] = bloc.into();
    if clair[0] != 0 {
        return None;
    }
    let domaine = u16::from_le_bytes([clair[14], clair[15]]);
    Some(Annonce { clair, route: [clair[11], clair[12], clair[13]], hote: nom_du_domaine(domaine)? })
}

pub fn nom_du_domaine(numero: u16) -> Option<String> {
    if numero < 256 {
        return DOMAINES.get(numero as usize).map(|d| d.to_string());
    }
    let mut entree = b"caBLEv2 tunnel server domain".to_vec();
    entree.extend_from_slice(&numero.to_le_bytes());
    entree.push(0);
    let mut valeur = petit_boutiste(&Sha256::digest(&entree)[..8]);
    let tld = [".com", ".org", ".net", ".info"][(valeur & 3) as usize];
    valeur >>= 2;
    let lettres = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut nom = String::new();
    while valeur != 0 {
        nom.push(lettres[(valeur & 31) as usize] as char);
        valeur >>= 5;
    }
    Some(format!("cable.{nom}{tld}"))
}

/// Ce que fait le téléphone : sert aux essais.
pub fn chiffrer_annonce(cle_eid: &[u8], clair: &[u8; 16]) -> Vec<u8> {
    let aes = aes::Aes256::new_from_slice(&cle_eid[..32]).expect("clé de 32 octets");
    let mut bloc = aes::Block::clone_from_slice(clair);
    aes.encrypt_block(&mut bloc);
    let mut sortie = bloc.to_vec();
    sortie.extend_from_slice(&hmac_sha256(&cle_eid[32..], &bloc)[..4]);
    sortie
}

// ---- Noise ----------------------------------------------------------------------

fn hkdf_noise(ck: &[u8], ikm: &[u8], n: usize) -> Vec<u8> {
    let h = hkdf::Hkdf::<Sha256>::new(Some(ck), ikm);
    let mut sortie = vec![0u8; 32 * n];
    h.expand(b"", &mut sortie).expect("longueur HKDF");
    sortie
}

pub fn ecdh(privee: &SecretKey, publique_brute: &[u8]) -> Result<Vec<u8>, String> {
    let pair = PublicKey::from_sec1_bytes(publique_brute).map_err(|_| "point P-256 invalide".to_string())?;
    Ok(p256::ecdh::diffie_hellman(privee.to_nonzero_scalar(), pair.as_affine()).raw_secret_bytes().to_vec())
}

fn gcm(cle: &[u8]) -> Aes256Gcm {
    Aes256Gcm::new_from_slice(cle).expect("clé de 32 octets")
}

pub struct Noise {
    ck: Vec<u8>,
    h: Vec<u8>,
    k: Vec<u8>,
    n: u32,
}

impl Noise {
    pub fn new(nom: &str) -> Noise {
        let mut ck = nom.as_bytes().to_vec();
        if ck.len() <= 32 {
            ck.resize(32, 0);
        } else {
            ck = Sha256::digest(&ck).to_vec();
        }
        Noise { h: ck.clone(), ck, k: Vec::new(), n: 0 }
    }

    pub fn mix_hash(&mut self, donnees: &[u8]) {
        let mut s = Sha256::new();
        s.update(&self.h);
        s.update(donnees);
        self.h = s.finalize().to_vec();
    }

    pub fn mix_key(&mut self, ikm: &[u8]) {
        let s = hkdf_noise(&self.ck, ikm, 2);
        (self.ck, self.k, self.n) = (s[..32].to_vec(), s[32..].to_vec(), 0);
    }

    pub fn mix_key_and_hash(&mut self, ikm: &[u8]) {
        let s = hkdf_noise(&self.ck, ikm, 3);
        self.ck = s[..32].to_vec();
        self.mix_hash(&s[32..64]);
        (self.k, self.n) = (s[64..].to_vec(), 0);
    }

    fn nonce(&mut self) -> [u8; 12] {
        let mut n = [0u8; 12];
        n[..4].copy_from_slice(&self.n.to_be_bytes());
        self.n += 1;
        n
    }

    pub fn chiffrer_et_hacher(&mut self, clair: &[u8]) -> Vec<u8> {
        let nonce = self.nonce();
        let chiffre = gcm(&self.k).encrypt(Nonce::from_slice(&nonce), Payload { msg: clair, aad: &self.h }).expect("AES-GCM");
        self.mix_hash(&chiffre);
        chiffre
    }

    pub fn dechiffrer_et_hacher(&mut self, chiffre: &[u8]) -> Result<Vec<u8>, String> {
        let nonce = self.nonce();
        let clair = gcm(&self.k).decrypt(Nonce::from_slice(&nonce), Payload { msg: chiffre, aad: &self.h }).map_err(|_| "poignée de main : message falsifié".to_string())?;
        self.mix_hash(chiffre);
        Ok(clair)
    }

    pub fn cles_de_trafic(&self) -> (Vec<u8>, Vec<u8>) {
        let s = hkdf_noise(&self.ck, b"", 2);
        (s[..32].to_vec(), s[32..].to_vec())
    }
}

/// La poignée de main côté PC, cas du QR code (KNpsk0).
pub struct Initiateur {
    noise: Noise,
    identite: SecretKey,
    ephemere: SecretKey,
}

impl Initiateur {
    pub fn premier_message(psk: &[u8], identite: &SecretKey, ephemere: SecretKey) -> (Initiateur, Vec<u8>) {
        let mut noise = Noise::new("Noise_KNpsk0_P256_AESGCM_SHA256");
        noise.mix_hash(&[1]);
        noise.mix_hash(&point(&identite.public_key(), false));
        noise.mix_key_and_hash(psk);
        let e = point(&ephemere.public_key(), false);
        noise.mix_hash(&e);
        noise.mix_key(&e);
        let mut message = e;
        message.extend(noise.chiffrer_et_hacher(b""));
        (Initiateur { noise, identite: identite.clone(), ephemere }, message)
    }

    pub fn reponse(mut self, message: &[u8]) -> Result<Chiffreur, String> {
        if message.len() != 65 + 16 {
            return Err(format!("réponse de poignée de main de taille {}", message.len()));
        }
        let pair = &message[..65];
        self.noise.mix_hash(pair);
        self.noise.mix_key(pair);
        self.noise.mix_key(&ecdh(&self.ephemere, pair)?);
        self.noise.mix_key(&ecdh(&self.identite, pair)?);
        if !self.noise.dechiffrer_et_hacher(&message[65..])?.is_empty() {
            return Err("poignée de main non vide".into());
        }
        let (ecriture, lecture) = self.noise.cles_de_trafic();
        Ok(Chiffreur { lecture, ecriture, n_lecture: 0, n_ecriture: 0 })
    }
}

pub struct Chiffreur {
    lecture: Vec<u8>,
    ecriture: Vec<u8>,
    n_lecture: u32,
    n_ecriture: u32,
}

impl Chiffreur {
    fn nonce(n: u32) -> [u8; 12] {
        let mut o = [0u8; 12];
        o[8..].copy_from_slice(&n.to_be_bytes());
        o
    }

    pub fn chiffrer(&mut self, clair: &[u8]) -> Vec<u8> {
        let taille = (clair.len() + 1 + 31) & !31;
        let bourrage = taille - clair.len() - 1;
        let mut message = clair.to_vec();
        message.resize(clair.len() + bourrage, 0);
        message.push(bourrage as u8);
        let sortie = gcm(&self.ecriture).encrypt(Nonce::from_slice(&Self::nonce(self.n_ecriture)), message.as_slice()).expect("AES-GCM");
        self.n_ecriture += 1;
        sortie
    }

    pub fn dechiffrer(&mut self, chiffre: &[u8]) -> Result<Vec<u8>, String> {
        let clair = gcm(&self.lecture).decrypt(Nonce::from_slice(&Self::nonce(self.n_lecture)), chiffre).map_err(|_| "message du téléphone illisible".to_string())?;
        self.n_lecture += 1;
        match clair.last() {
            Some(&b) if (b as usize) < clair.len() => Ok(clair[..clair.len() - b as usize - 1].to_vec()),
            _ => Err("bourrage invalide".into()),
        }
    }
}

// ---- WebSocket ------------------------------------------------------------------

/// Un client WebSocket minimal (RFC 6455), messages binaires seulement, sur
/// une connexion TLS déjà ouverte par l'appelant.
pub struct Tunnel<S: Read + Write> {
    s: S,
    tampon: Vec<u8>,
}

impl<S: Read + Write> Tunnel<S> {
    pub fn ouvrir(mut s: S, hote: &str, chemin: &str) -> Result<Tunnel<S>, String> {
        let cle = crate::cles_acces::b64_standard(&hasard::<16>());
        let demande = format!("GET {chemin} HTTP/1.1\r\nHost: {hote}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {cle}\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Protocol: fido.cable\r\n\r\n");
        s.write_all(demande.as_bytes()).map_err(|e| e.to_string())?;
        s.flush().map_err(|e| e.to_string())?;
        let mut tete = Vec::new();
        let mut morceau = [0u8; 4096];
        let fin = loop {
            if let Some(i) = tete.windows(4).position(|w| w == b"\r\n\r\n") {
                break i;
            }
            let n = s.read(&mut morceau).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("le serveur de tunnel a fermé".into());
            }
            tete.extend_from_slice(&morceau[..n]);
        };
        let tampon = tete[fin + 4..].to_vec();
        let texte = String::from_utf8_lossy(&tete[..fin]).into_owned();
        let mut lignes = texte.split("\r\n");
        let premiere = lignes.next().unwrap_or("");
        if !format!("{premiere} ").contains(" 101 ") {
            return Err(format!("serveur de tunnel : {premiere}"));
        }
        let champ = |nom: &str| texte.split("\r\n").skip(1).find_map(|l| l.split_once(':').filter(|(n, _)| n.trim().eq_ignore_ascii_case(nom)).map(|(_, v)| v.trim().to_string()));
        let attendu = crate::cles_acces::b64_standard(&sha1(format!("{cle}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()));
        if champ("sec-websocket-accept").as_deref() != Some(attendu.as_str()) || champ("sec-websocket-protocol").as_deref() != Some("fido.cable") {
            return Err("le serveur de tunnel n'a pas accepté le protocole".into());
        }
        Ok(Tunnel { s, tampon })
    }

    fn lire(&mut self, n: usize) -> Result<Vec<u8>, String> {
        let mut morceau = vec![0u8; 65536];
        while self.tampon.len() < n {
            let lu = self.s.read(&mut morceau).map_err(|e| e.to_string())?;
            if lu == 0 {
                return Err("tunnel fermé".into());
            }
            self.tampon.extend_from_slice(&morceau[..lu]);
        }
        Ok(self.tampon.drain(..n).collect())
    }

    pub fn envoyer(&mut self, donnees: &[u8], code: u8) -> Result<(), String> {
        let masque = hasard::<4>();
        let n = donnees.len();
        let mut trame = vec![0x80 | code];
        if n < 126 {
            trame.push(0x80 | n as u8);
        } else if n < 65536 {
            trame.push(0x80 | 126);
            trame.extend_from_slice(&(n as u16).to_be_bytes());
        } else {
            trame.push(0x80 | 127);
            trame.extend_from_slice(&(n as u64).to_be_bytes());
        }
        trame.extend_from_slice(&masque);
        trame.extend(donnees.iter().enumerate().map(|(i, b)| b ^ masque[i % 4]));
        self.s.write_all(&trame).and_then(|_| self.s.flush()).map_err(|e| e.to_string())
    }

    pub fn recevoir(&mut self) -> Result<Vec<u8>, String> {
        let mut message = Vec::new();
        loop {
            let t = self.lire(2)?;
            let (a, b) = (t[0], t[1]);
            let mut n = (b & 0x7f) as usize;
            if n == 126 {
                let l = self.lire(2)?;
                n = u16::from_be_bytes([l[0], l[1]]) as usize;
            } else if n == 127 {
                let l = self.lire(8)?;
                n = u64::from_be_bytes(l.try_into().unwrap_or_default()) as usize;
            }
            let masque = if b & 0x80 != 0 { Some(self.lire(4)?) } else { None };
            let mut donnees = self.lire(n)?;
            if let Some(m) = masque {
                donnees.iter_mut().enumerate().for_each(|(i, x)| *x ^= m[i % 4]);
            }
            match a & 0x0f {
                8 => return Err("le téléphone a fermé le tunnel".into()),
                9 => {
                    self.envoyer(&donnees, 10)?;
                    continue;
                }
                10 => continue,
                _ => {}
            }
            message.extend(donnees);
            if a & 0x80 != 0 {
                return Ok(message);
            }
        }
    }

    pub fn fermer(&mut self) {
        let _ = self.envoyer(&[0x03, 0xe8], 8);
    }
}

/// SHA-1, pour la seule poignée de main WebSocket (RFC 6455 l'impose).
pub fn sha1(donnees: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut m = donnees.to_vec();
    let bits = (donnees.len() as u64).wrapping_mul(8);
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend_from_slice(&bits.to_be_bytes());
    for bloc in m.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([bloc[4 * i], bloc[4 * i + 1], bloc[4 * i + 2], bloc[4 * i + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut sortie = [0u8; 20];
    for (i, x) in h.iter().enumerate() {
        sortie[4 * i..4 * i + 4].copy_from_slice(&x.to_be_bytes());
    }
    sortie
}

// ---- La session -----------------------------------------------------------------

/// Un QR code, et ce qui suit quand un téléphone le lit.
pub struct Session {
    pub identite: SecretKey,
    pub secret: [u8; 16],
    pub cle_eid: Vec<u8>,
    pub id_tunnel: Vec<u8>,
    pub genre: String,
    pub annonce: Option<Annonce>,
}

impl Session {
    pub fn new(genre: &str) -> Session {
        let secret = hasard::<16>();
        Session {
            identite: SecretKey::random(&mut p256::elliptic_curve::rand_core::OsRng),
            cle_eid: deriver(&secret, b"", EID_KEY, 64),
            id_tunnel: deriver(&secret, b"", TUNNEL_ID, 16),
            secret,
            genre: genre.into(),
            annonce: None,
        }
    }

    pub fn texte_qr_a(&self, maintenant: i64) -> String {
        let t = table(vec![
            (0.into(), point(&self.identite.public_key(), true).into()),
            (1.into(), self.secret.to_vec().into()),
            (2.into(), (DOMAINES.len() as i64).into()),
            (3.into(), maintenant.into()),
            (4.into(), false.into()),
            (5.into(), self.genre.as_str().into()),
        ]);
        format!("FIDO:/{}", en_chiffres(&cbor(&t)))
    }

    pub fn texte_qr(&self) -> String {
        let maintenant = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        self.texte_qr_a(maintenant)
    }

    /// Appelée pour chaque annonce Bluetooth vue ; vrai si c'est la nôtre.
    pub fn essayer_annonce(&mut self, donnees: &[u8]) -> bool {
        match lire_annonce(&self.cle_eid, donnees) {
            Some(a) => {
                self.annonce = Some(a);
                true
            }
            None => false,
        }
    }

    /// Le chemin du tunnel, une fois le téléphone entendu.
    pub fn chemin(&self) -> Option<(String, String)> {
        let a = self.annonce.as_ref()?;
        Some((a.hote.clone(), format!("/cable/connect/{}/{}", hex_majuscules(&a.route), hex_majuscules(&self.id_tunnel))))
    }

    /// Envoie la demande CTAP2 (octet de commande + CBOR) par la connexion
    /// TLS `s` (ouverte vers `chemin().0`, port 443) ; rend la réponse.
    pub fn transmettre<S: Read + Write>(&self, s: S, requete: &[u8]) -> Result<Vec<u8>, String> {
        let (hote, chemin) = self.chemin().ok_or("aucun téléphone n'a encore répondu")?;
        let a = self.annonce.as_ref().ok_or("aucun téléphone n'a encore répondu")?;
        let psk = deriver(&self.secret, &a.clair, PSK, 32);
        let mut tunnel = Tunnel::ouvrir(s, &hote, &chemin)?;
        let r = (|| {
            let (main, premier) = Initiateur::premier_message(&psk, &self.identite, SecretKey::random(&mut p256::elliptic_curve::rand_core::OsRng));
            tunnel.envoyer(&premier, 2)?;
            let mut message = tunnel.recevoir()?;
            if message == [0] {
                message = tunnel.recevoir()?; // le signal « le téléphone est là » du serveur
            }
            let mut chiffreur = main.reponse(&message)?;
            // Le premier message du téléphone : son getInfo (révision 1 : CBOR nu).
            let premier = chiffreur.dechiffrer(&tunnel.recevoir()?)?;
            if let Ok((t @ Cbor::Table(_), _)) = decbor(&premier) {
                if let Some(versions) = t.n(3) {
                    if !versions.liste().iter().any(|v| v.texte() == Some("ctap")) {
                        return Err("ce téléphone ne propose pas de clé d'accès".to_string());
                    }
                }
            }
            let mut demande = vec![1u8];
            demande.extend_from_slice(requete);
            tunnel.envoyer(&chiffreur.chiffrer(&demande), 2)?;
            let reponse = loop {
                let recu = chiffreur.dechiffrer(&tunnel.recevoir()?)?;
                match recu.first() {
                    None => continue,
                    Some(1) => break recu[1..].to_vec(),
                    Some(0) => return Err("le téléphone a arrêté".to_string()),
                    _ => {} // 2 = mise à jour (liaison), 3 = JSON : rien à en faire ici.
                }
            };
            let _ = tunnel.envoyer(&chiffreur.chiffrer(&[0]), 2);
            Ok(reponse)
        })();
        tunnel.fermer();
        r
    }
}

fn hex_majuscules(o: &[u8]) -> String {
    o.iter().map(|b| format!("{b:02X}")).collect()
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn les_chiffres_aller_retour() {
        for n in 0..40usize {
            let o: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8 ^ 0xa5).collect();
            assert_eq!(depuis_chiffres(&en_chiffres(&o)).unwrap(), o, "{n} octets");
        }
        assert_eq!(en_chiffres(&[0xff; 7]), "72057594037927935");
    }

    #[test]
    fn sha1_connu() {
        let h = sha1(b"abc");
        assert_eq!(hex_majuscules(&h), "A9993E364706816ABA3E25717850C26C9CD0D89D");
        assert_eq!(hex_majuscules(&sha1(b"")), "DA39A3EE5E6B4B0D3255BFEF95601890AFD80709");
    }

    #[test]
    fn domaines() {
        assert_eq!(nom_du_domaine(0).as_deref(), Some("cable.ua5v.com"));
        assert_eq!(nom_du_domaine(1).as_deref(), Some("cable.auth.com"));
        assert_eq!(nom_du_domaine(2), None);
        assert!(nom_du_domaine(300).unwrap().starts_with("cable."));
    }

    #[test]
    fn annonce_aller_retour() {
        let mut s = Session::new("ga");
        let mut clair = [0u8; 16];
        clair[1..11].copy_from_slice(&hasard::<10>());
        clair[11..14].copy_from_slice(&[0xab, 0xcd, 0xef]);
        let annonce = chiffrer_annonce(&s.cle_eid, &clair);
        let mut abimee = annonce.clone();
        abimee[3] ^= 1;
        assert!(!s.essayer_annonce(&abimee));
        assert!(s.essayer_annonce(&annonce));
        let (hote, chemin) = s.chemin().unwrap();
        assert_eq!(hote, "cable.ua5v.com");
        assert!(chemin.starts_with("/cable/connect/ABCDEF/"));
        assert!(s.texte_qr().starts_with("FIDO:/"));
    }

    /// Le téléphone, du côté répondeur de KNpsk0, pour l'essai.
    fn repondre(psk: &[u8], identite_pc: &PublicKey, message: &[u8]) -> (Vec<u8>, Chiffreur) {
        let mut n = Noise::new("Noise_KNpsk0_P256_AESGCM_SHA256");
        n.mix_hash(&[1]);
        n.mix_hash(&point(identite_pc, false));
        n.mix_key_and_hash(psk);
        let e_pc = &message[..65];
        n.mix_hash(e_pc);
        n.mix_key(e_pc);
        assert!(n.dechiffrer_et_hacher(&message[65..]).unwrap().is_empty());
        let e = SecretKey::random(&mut p256::elliptic_curve::rand_core::OsRng);
        let ep = point(&e.public_key(), false);
        n.mix_hash(&ep);
        n.mix_key(&ep);
        n.mix_key(&ecdh(&e, e_pc).unwrap());
        let id = PublicKey::from_sec1_bytes(&point(identite_pc, false)).unwrap();
        n.mix_key(&p256::ecdh::diffie_hellman(e.to_nonzero_scalar(), id.as_affine()).raw_secret_bytes().to_vec());
        let mut r = ep;
        r.extend(n.chiffrer_et_hacher(b""));
        let (lecture, ecriture) = n.cles_de_trafic();
        (r, Chiffreur { lecture, ecriture, n_lecture: 0, n_ecriture: 0 })
    }

    #[test]
    fn poignee_de_main_et_messages() {
        let identite = SecretKey::random(&mut p256::elliptic_curve::rand_core::OsRng);
        let psk = hasard::<32>();
        let (main, m1) = Initiateur::premier_message(&psk, &identite, SecretKey::random(&mut p256::elliptic_curve::rand_core::OsRng));
        let (m2, mut tel) = repondre(&psk, &identite.public_key(), &m1);
        let mut pc = main.reponse(&m2).unwrap();
        for taille in [0, 1, 31, 32, 200] {
            let clair: Vec<u8> = (0..taille).map(|i| i as u8).collect();
            assert_eq!(tel.dechiffrer(&pc.chiffrer(&clair)).unwrap(), clair);
            assert_eq!(pc.dechiffrer(&tel.chiffrer(&clair)).unwrap(), clair);
        }
    }

    /// Une connexion en mémoire : ce que le PC écrit, et ce qu'il lira.
    struct Memoire {
        entree: std::io::Cursor<Vec<u8>>,
        sortie: Vec<u8>,
    }
    impl Read for Memoire {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.entree.read(b)
        }
    }
    impl Write for Memoire {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.sortie.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn websocket() {
        // La réponse du serveur dépend de la clé tirée : on la refait comme lui.
        let mut m = Memoire { entree: std::io::Cursor::new(Vec::new()), sortie: Vec::new() };
        assert!(Tunnel::ouvrir(&mut m, "h", "/x").is_err());
        let demande = String::from_utf8(m.sortie.clone()).unwrap();
        let cle = demande.split("Sec-WebSocket-Key: ").nth(1).unwrap().split("\r\n").next().unwrap();
        let accepte = crate::cles_acces::b64_standard(&sha1(format!("{cle}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()));
        let mut entree = format!("HTTP/1.1 101 Switching Protocols\r\nSec-WebSocket-Accept: {accepte}\r\nSec-WebSocket-Protocol: fido.cable\r\n\r\n").into_bytes();
        entree.extend([0x82, 3, 7, 8, 9]); // une trame binaire non masquée
        entree.extend([0x02, 1, 1, 0x80, 1, 2]); // un message en deux morceaux
        let mut t = Tunnel { s: Memoire { entree: std::io::Cursor::new(entree), sortie: Vec::new() }, tampon: Vec::new() };
        // Sauter l'entête comme le ferait ouvrir().
        let _ = t.lire(demande.len().min(0));
        let tete_fin = {
            let b = t.s.entree.get_ref().clone();
            b.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4
        };
        t.s.entree.set_position(tete_fin as u64);
        assert_eq!(t.recevoir().unwrap(), [7, 8, 9]);
        assert_eq!(t.recevoir().unwrap(), [1, 2]);
        t.envoyer(&[1, 2, 3], 2).unwrap();
        let s = &t.s.sortie;
        assert_eq!((s[0], s[1]), (0x82, 0x83));
        assert_eq!(s[6..9].iter().enumerate().map(|(i, b)| b ^ s[2 + i % 4]).collect::<Vec<_>>(), [1, 2, 3]);
    }
}

#[cfg(test)]
mod comparaison {
    use super::*;

    /// `cargo test comparaison -- --ignored --nocapture` : les valeurs que
    /// l'ancien hybride.py donnait pour les mêmes entrées.
    #[test]
    #[ignore]
    fn valeurs_fixes() {
        let secret: Vec<u8> = (1..=16).collect();
        let cle_eid = deriver(&secret, b"", EID_KEY, 64);
        println!("eid {}", hex_majuscules(&cle_eid));
        println!("psk {}", hex_majuscules(&deriver(&secret, b"sel", PSK, 32)));
        println!("chiffres {}", en_chiffres(&(0..23).collect::<Vec<u8>>()));
        println!("domaine {}", nom_du_domaine(300).unwrap());
        let clair: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 0xab, 0xcd, 0xef, 0, 0];
        println!("annonce {}", hex_majuscules(&chiffrer_annonce(&cle_eid, &clair)));
        let identite = SecretKey::from_slice(&[7u8; 32]).unwrap();
        let ephemere = SecretKey::from_slice(&[9u8; 32]).unwrap();
        let (_, m) = Initiateur::premier_message(&[5u8; 32], &identite, ephemere);
        println!("noise {}", hex_majuscules(&m));
        let mut c = Chiffreur { lecture: vec![1; 32], ecriture: vec![2; 32], n_lecture: 0, n_ecriture: 0 };
        println!("trafic {}", hex_majuscules(&c.chiffrer(b"bonjour")));
    }
}
