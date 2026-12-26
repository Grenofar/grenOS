//! temprep — envoyer des commandes à un autre PC du réseau, et recevoir leur
//! sortie (26 novembre ; en Rust le 10 décembre, même protocole : un PC
//! encore en Python et un PC à jour se parlent).
//!
//! Grenofar : « il permet d'envoyer des commandes à distance, toi tu les
//! envoies sur un autre PC et tu reçois les output ».
//!
//! Sur le PC qu'on aide, la personne ouvre la séance avec un code :
//!
//! ```text
//! sudo grenget temprep ouvrir K7Q2-M9XA-P4TD
//! ```
//!
//! Depuis le PC qui aide (une personne, ou Claude dans son terminal) :
//!
//! ```text
//! grenget temprep envoyer K7Q2-M9XA-P4TD -- lspci -nnk
//! grenget temprep envoyer K7Q2-M9XA-P4TD < script.sh
//! grenget temprep poser   K7Q2-M9XA-P4TD pilote.deb /tmp/pilote.deb
//! grenget temprep prendre K7Q2-M9XA-P4TD /var/log/Xorg.0.log
//! grenget temprep fermer  K7Q2-M9XA-P4TD
//! ```
//!
//! LES RÈGLES, parce qu'un PC qui exécute les commandes d'un autre est une
//! porte :
//!
//! - TEMPORAIRE. Ouvert tant que la fenêtre l'est : Ctrl+C, `fermer`, ou deux
//!   heures sans commande, et c'est fini. Rien ne reste : ni service, ni règle
//!   de pare-feu (celle qu'on pose vit dans le noyau seulement).
//! - LE CODE EST LA CLÉ. 12 caractères tirés au hasard (60 bits), d'où scrypt
//!   tire la clé pré-partagée de TLS 1.3 (OpenSSL, comme le Python). Sans le
//!   code, pas de connexion. Un PC qui présenterait un certificat est refusé.
//! - LE RÉSEAU LOCAL SEULEMENT. Une connexion venue d'ailleurs que des réseaux
//!   du PC est fermée avant le moindre échange.
//! - TOUT S'AFFICHE sur le PC aidé : chaque commande, d'où elle vient, son
//!   code de retour.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use openssl::ssl::{Ssl, SslContext, SslContextBuilder, SslMethod, SslStream, SslVerifyMode, SslVersion};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const VERSION: i64 = 1;
const PORT: u16 = 47811;
const IDENTITE: &str = "grenos-temprep-1";
const SEL: &[u8] = b"grenos-temprep-1";
// Crockford : ni I, ni L, ni O, ni U — rien qui se confonde à la main.
const ALPHABET: &[u8] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const INACTIVITE: u64 = 2 * 3600;
const DELAI_COMMANDE: i64 = 30 * 60;
const TAILLE_MAX: usize = 96 * 1024 * 1024;

// ---- La langue, comme grenget (et celle de la personne quand on est sous sudo)

fn maison_de(nom: &str) -> Option<String> {
    let c = std::ffi::CString::new(nom).ok()?;
    // SAFETY: getpwnam rend une structure statique, lue aussitôt.
    unsafe {
        let p = libc::getpwnam(c.as_ptr());
        (!p.is_null()).then(|| std::ffi::CStr::from_ptr((*p).pw_dir).to_string_lossy().into_owned())
    }
}

fn nom_de(uid: u32) -> String {
    // SAFETY: getpwuid rend une structure statique, lue aussitôt.
    unsafe {
        let p = libc::getpwuid(uid);
        if p.is_null() {
            return uid.to_string();
        }
        std::ffi::CStr::from_ptr((*p).pw_name).to_string_lossy().into_owned()
    }
}

fn euid() -> u32 {
    // SAFETY: geteuid ne fait que lire.
    unsafe { libc::geteuid() }
}

fn maison() -> String {
    std::env::var("HOME").unwrap_or_else(|_| maison_de(&nom_de(euid())).unwrap_or_else(|| "/".into()))
}

fn francais() -> bool {
    static FR: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FR.get_or_init(|| {
        let mut maisons = vec![maison()];
        if let Some(m) = std::env::var("SUDO_USER").ok().and_then(|u| maison_de(&u)) {
            maisons.insert(0, m);
        }
        for m in maisons {
            if let Ok(v) = std::fs::read_to_string(format!("{m}/.config/grenos/langue")) {
                match v.trim() {
                    "fr" => return true,
                    "en" => return false,
                    _ => {}
                }
            }
        }
        std::env::var("LANG").unwrap_or_default().starts_with("fr")
    })
}

fn t(en: &str, fr: &str) -> String {
    if francais() { fr.into() } else { en.into() }
}

const BLEU: &str = "96;165;250";
const VIOLET: &str = "167;139;250";
const GRIS: &str = "148;161;186";
const VERT: &str = "43;196;138";
const ROUGE: &str = "239;77;94";
const JAUNE: &str = "250;204;21";

fn c(rvb: &str, texte: &str, gras: bool) -> String {
    // SAFETY: isatty ne fait que lire.
    let couleur = unsafe { libc::isatty(2) } == 1 && std::env::var_os("NO_COLOR").is_none();
    if !couleur {
        return texte.into();
    }
    format!("\x1b[{}38;2;{rvb}m{texte}\x1b[0m", if gras { "1;" } else { "" })
}

static ECRAN: Mutex<()> = Mutex::new(());

/// Ce que voit la personne. Sur stderr : stdout reste la sortie distante.
fn dire(texte: &str) {
    let _v = ECRAN.lock().unwrap_or_else(|e| e.into_inner());
    eprintln!("{texte}");
}

fn non(texte: &str) {
    dire(&format!("{}{texte}", c(ROUGE, "✗ ", false)));
}

enum Erreur {
    Refus(String),
    Connexion(String),
    Autre(String),
}

impl From<std::io::Error> for Erreur {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted | std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => Erreur::Connexion(e.to_string()),
            _ => Erreur::Autre(e.to_string()),
        }
    }
}

// ---- Le code et la clé ---------------------------------------------------------

fn nouveau_code() -> String {
    let mut o = [0u8; 12];
    getrandom::getrandom(&mut o).expect("hasard du système");
    // 256 est un multiple de 32 : chaque lettre a la même chance.
    let s: String = o.iter().map(|b| ALPHABET[(*b % 32) as usize] as char).collect();
    format!("{}-{}-{}", &s[0..4], &s[4..8], &s[8..12])
}

/// « k7q2 m9xa-p4td » → « K7Q2M9XAP4TD » ; None si ce n'est pas un code.
fn normaliser(code: &str) -> Option<String> {
    let s: String = code.to_uppercase().chars().filter(|c| *c != '-' && *c != ' ').map(|c| match c {
        'O' => '0',
        'I' | 'L' => '1',
        c => c,
    }).collect();
    (s.chars().count() == 12 && s.bytes().all(|b| ALPHABET.contains(&b))).then_some(s)
}

fn cle(code: &str) -> Vec<u8> {
    let mut k = vec![0u8; 32];
    openssl::pkcs5::scrypt(code.as_bytes(), SEL, 1 << 14, 8, 1, 64 * 1024 * 1024, &mut k).expect("scrypt");
    k
}

/// Ce qu'on garde en cache pour retrouver le PC : jamais le code.
fn empreinte(psk: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(b"cache");
    h.update(psk);
    h.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn contexte_serveur(psk: &[u8]) -> Result<SslContext, Erreur> {
    let psk = psk.to_vec();
    let mut b = SslContextBuilder::new(SslMethod::tls_server()).map_err(|e| Erreur::Autre(e.to_string()))?;
    b.set_min_proto_version(Some(SslVersion::TLS1_3)).map_err(|e| Erreur::Autre(e.to_string()))?;
    b.set_psk_server_callback(move |_, identite, sortie| {
        if identite != Some(IDENTITE.as_bytes()) || sortie.len() < psk.len() {
            return Ok(0);
        }
        sortie[..psk.len()].copy_from_slice(&psk);
        Ok(psk.len())
    });
    Ok(b.build())
}

fn contexte_client(psk: &[u8]) -> Result<SslContext, Erreur> {
    let psk = psk.to_vec();
    let mut b = SslContextBuilder::new(SslMethod::tls_client()).map_err(|e| Erreur::Autre(e.to_string()))?;
    b.set_min_proto_version(Some(SslVersion::TLS1_3)).map_err(|e| Erreur::Autre(e.to_string()))?;
    // L'authentification est la clé pré-partagée, pas un certificat...
    b.set_verify(SslVerifyMode::NONE);
    b.set_psk_client_callback(move |_, _indice, identite, sortie| {
        let id = IDENTITE.as_bytes();
        if identite.len() <= id.len() || sortie.len() < psk.len() {
            return Ok(0);
        }
        identite[..id.len()].copy_from_slice(id);
        identite[id.len()] = 0;
        sortie[..psk.len()].copy_from_slice(&psk);
        Ok(psk.len())
    });
    Ok(b.build())
}

// ---- Le réseau local -----------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
struct Reseau {
    ip: Ipv4Addr,
    prefixe: u8,
}

impl Reseau {
    fn masque(&self) -> u32 {
        if self.prefixe == 0 { 0 } else { u32::MAX << (32 - self.prefixe as u32) }
    }
    fn contient(&self, ip: Ipv4Addr) -> bool {
        u32::from(ip) & self.masque() == u32::from(self.ip) & self.masque()
    }
    fn reseau(&self) -> String {
        format!("{}/{}", Ipv4Addr::from(u32::from(self.ip) & self.masque()), self.prefixe)
    }
}

fn lire_reseau(texte: &str) -> Option<Reseau> {
    let (ip, p) = texte.split_once('/')?;
    let prefixe: u8 = p.parse().ok()?;
    (prefixe <= 32).then_some(Reseau { ip: ip.parse().ok()?, prefixe })
}

/// Les réseaux IPv4 de ce PC (192.168.68.0/22…), sans la boucle locale.
fn reseaux_locaux() -> Vec<Reseau> {
    let mut reseaux: Vec<Reseau> = Command::new("ip").args(["-4", "-o", "addr", "show", "scope", "global"]).output().ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().filter_map(|l| {
            let mots: Vec<&str> = l.split_whitespace().collect();
            mots.iter().position(|m| *m == "inet").and_then(|i| mots.get(i + 1)).and_then(|a| lire_reseau(a))
        }).collect()).unwrap_or_default();
    if reseaux.is_empty() {
        // Sans `ip` : l'adresse de sortie, et son /24.
        if let Ok(s) = std::net::UdpSocket::bind("0.0.0.0:0") {
            if s.connect("192.0.2.1:9").is_ok() {
                if let Ok(SocketAddr::V4(a)) = s.local_addr() {
                    reseaux.push(Reseau { ip: *a.ip(), prefixe: 24 });
                }
            }
        }
    }
    reseaux
}

fn de_chez_nous(adresse: &SocketAddr, reseaux: &[Reseau]) -> bool {
    let ip = match adresse {
        SocketAddr::V4(a) => *a.ip(),
        SocketAddr::V6(a) => match a.ip().to_ipv4_mapped() {
            Some(ip) => ip,
            None => return a.ip().is_loopback(),
        },
    };
    ip.is_loopback() || reseaux.iter().any(|r| r.contient(ip))
}

// ---- Le protocole : une ligne JSON par message, dans TLS -----------------------

type Flux = BufReader<SslStream<TcpStream>>;

fn ecrire(flux: &mut Flux, message: &Value) -> std::io::Result<()> {
    let mut ligne = serde_json::to_vec(message).unwrap_or_default();
    ligne.push(b'\n');
    let s = flux.get_mut();
    s.write_all(&ligne)?;
    s.flush()
}

fn lire(flux: &mut Flux) -> Result<Option<Value>, Erreur> {
    let mut ligne = Vec::new();
    let n = flux.by_ref().take(TAILLE_MAX as u64 + 1).read_until(b'\n', &mut ligne)?;
    if n == 0 {
        return Ok(None);
    }
    if ligne.len() > TAILLE_MAX {
        return Err(Erreur::Refus(t("message too large", "message trop gros")));
    }
    serde_json::from_slice(&ligne).map(Some).map_err(|e| Erreur::Autre(e.to_string()))
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64(o: &[u8]) -> String {
    let mut s = String::with_capacity(o.len().div_ceil(3) * 4);
    for c in o.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for j in 0..4 {
            s.push(if j <= c.len() { B64[(n >> (18 - 6 * j)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

/// base64 ordinaire et stricte, comme `b64decode(validate=True)`.
fn deb64(t: &str) -> Result<Vec<u8>, String> {
    let t = t.as_bytes();
    if t.len() % 4 != 0 {
        return Err("Incorrect padding".into());
    }
    let mut sortie = Vec::with_capacity(t.len() / 4 * 3);
    for (k, bloc) in t.chunks(4).enumerate() {
        let dernier = k == t.len() / 4 - 1;
        let mut n = 0u32;
        let mut egal = 0;
        for &c in bloc {
            let v = match c {
                b'=' if dernier => {
                    egal += 1;
                    0
                }
                _ if egal > 0 => return Err("Non-base64 digit found".into()),
                _ => B64.iter().position(|&x| x == c).ok_or("Non-base64 digit found")? as u32,
            };
            n = n << 6 | v;
        }
        if egal > 2 {
            return Err("Excess data after padding".into());
        }
        sortie.extend_from_slice(&n.to_be_bytes()[1..4 - egal]);
    }
    Ok(sortie)
}

/// Décode l'UTF-8 au fil de l'eau : un caractère coupé entre deux morceaux
/// attend le suivant ; un octet faux devient « � ».
#[derive(Default)]
struct Decodeur {
    reste: Vec<u8>,
}

impl Decodeur {
    fn decoder(&mut self, morceau: &[u8], fin: bool) -> String {
        self.reste.extend_from_slice(morceau);
        let mut sortie = String::new();
        loop {
            match std::str::from_utf8(&self.reste) {
                Ok(s) => {
                    sortie.push_str(s);
                    self.reste.clear();
                    return sortie;
                }
                Err(e) => {
                    let bon = e.valid_up_to();
                    sortie.push_str(std::str::from_utf8(&self.reste[..bon]).unwrap_or_default());
                    match e.error_len() {
                        Some(n) => {
                            sortie.push('\u{fffd}');
                            self.reste.drain(..bon + n);
                        }
                        None if fin => {
                            sortie.push('\u{fffd}');
                            self.reste.clear();
                            return sortie;
                        }
                        None => {
                            self.reste.drain(..bon);
                            return sortie;
                        }
                    }
                }
            }
        }
    }
}

// ==== LE PC QU'ON AIDE : `ouvrir` ==============================================

struct Seance {
    psk: Vec<u8>,
    inactivite: Duration,
    etat: Mutex<(usize, Instant)>,
    fin: AtomicBool,
    reseaux: Vec<Reseau>,
}

impl Seance {
    fn activite(&self, delta: isize) {
        let mut e = self.etat.lock().unwrap_or_else(|x| x.into_inner());
        e.0 = (e.0 as isize + delta).max(0) as usize;
        e.1 = Instant::now();
    }
    fn en_cours(&self) -> usize {
        self.etat.lock().unwrap_or_else(|x| x.into_inner()).0
    }
    fn endormie(&self) -> bool {
        let e = self.etat.lock().unwrap_or_else(|x| x.into_inner());
        e.0 == 0 && e.1.elapsed() > self.inactivite
    }
}

fn environnement(commande: &mut Command) {
    commande.envs([("DEBIAN_FRONTEND", "noninteractive"), ("TERM", "dumb"), ("PAGER", "cat"), ("SYSTEMD_PAGER", "cat"), ("APT_LISTCHANGES_FRONTEND", "none"), ("NO_COLOR", "1"), ("SYSTEMD_COLORS", "0")]);
    if std::env::var_os("PATH").is_none() {
        commande.env("PATH", "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin");
    }
}

/// La commande dans bash, sa sortie renvoyée au fil de l'eau. Si l'autre PC
/// s'en va, elle continue jusqu'au bout (un apt coupé au milieu casse plus
/// qu'il ne répare) : sa sortie est seulement perdue.
fn executer(envoyer: &mut dyn FnMut(Value), commande: &str, delai: u64) -> i32 {
    let mut c = Command::new("/bin/bash");
    c.args(["-c", commande]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).current_dir("/").process_group(0);
    environnement(&mut c);
    let mut p = match c.spawn() {
        Ok(p) => p,
        Err(e) => {
            envoyer(json!({"t": "e", "d": format!("{e}\n")}));
            return 127;
        }
    };
    let (envoi, reception) = mpsc::channel::<(&'static str, Option<Vec<u8>>)>();
    for (nom, tube) in [("o", p.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>)), ("e", p.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>))] {
        let Some(mut tube) = tube else { continue };
        let envoi = envoi.clone();
        std::thread::spawn(move || {
            let mut tampon = vec![0u8; 65536];
            loop {
                match tube.read(&mut tampon) {
                    Ok(0) | Err(_) => {
                        let _ = envoi.send((nom, None));
                        return;
                    }
                    Ok(n) => {
                        if envoi.send((nom, Some(tampon[..n].to_vec()))).is_err() {
                            return;
                        }
                    }
                }
            }
        });
    }
    drop(envoi);
    let mut decodeurs: BTreeMap<&str, Decodeur> = BTreeMap::new();
    let mut ouverts = 2;
    let debut = Instant::now();
    let mut fini_a: Option<Instant> = None;
    let mut trop_long = false;
    while ouverts > 0 {
        if debut.elapsed() > Duration::from_secs(delai) {
            trop_long = true;
            // SAFETY: tuer le groupe de la commande lancée ici.
            unsafe { libc::kill(-(p.id() as i32), libc::SIGKILL) };
            break;
        }
        if p.try_wait().ok().flatten().is_some() {
            // Un processus lancé en arrière-plan garde les tubes ouverts : on
            // n'attend pas sa fin, deux secondes après celle de la commande.
            let f = *fini_a.get_or_insert_with(Instant::now);
            if f.elapsed() > Duration::from_secs(2) {
                break;
            }
        }
        match reception.recv_timeout(Duration::from_millis(500)) {
            Ok((nom, morceau)) => {
                let fin = morceau.is_none();
                if fin {
                    ouverts -= 1;
                }
                let texte = decodeurs.entry(nom).or_default().decoder(morceau.as_deref().unwrap_or_default(), fin);
                if !texte.is_empty() {
                    envoyer(json!({"t": nom, "d": texte}));
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let mut code = None;
    for _ in 0..50 {
        if let Ok(Some(s)) = p.try_wait() {
            code = Some(s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0)));
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    if trop_long {
        envoyer(json!({"t": "e", "d": t(&format!("\n[temprep] stopped after {delai} s\n"), &format!("\n[temprep] arrêtée après {delai} s\n"))}));
        return 124;
    }
    code.unwrap_or(255)
}

fn heure() -> String {
    // SAFETY: localtime_r écrit dans `tm`, que l'on possède.
    unsafe {
        let mut now: libc::time_t = 0;
        libc::time(&mut now);
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
    }
}

fn nom_d_hote() -> String {
    let mut o = [0u8; 256];
    // SAFETY: gethostname écrit au plus 256 octets dans `o`.
    unsafe { libc::gethostname(o.as_mut_ptr() as *mut libc::c_char, o.len()) };
    String::from_utf8_lossy(o.split(|b| *b == 0).next().unwrap_or_default()).into_owned()
}

fn entier(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

fn texte_de(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".into(),
        autre => autre.to_string(),
    }
}

/// Une commande telle qu'on la montre à la personne : TOUT s'affiche, c'est la
/// promesse. Un signe de contrôle dans la commande (« efface la ligne »,
/// « remonte ») la ferait disparaître de son écran.
fn montrable(commande: &str) -> String {
    commande.replace('\n', " ⏎ ").chars().map(|c| if c.is_control() { '·' } else { c }).collect()
}

/// Pose un fichier neuf, à root seul tant que ses vrais droits ne sont pas mis,
/// et jamais à travers un lien déjà posé là.
fn poser_fichier(chemin: &str, donnees: &[u8], mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(chemin)?;
    f.write_all(donnees)?;
    f.set_permissions(std::fs::Permissions::from_mode(mode))
}

fn servir(seance: &Seance, conn: TcpStream, qui: String, ctx: &SslContext) {
    let _ = conn.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = conn.set_write_timeout(Some(Duration::from_secs(15)));
    let Ok(ssl) = Ssl::new(ctx) else { return };
    // Mauvais code, ou quelqu'un qui frappe à la porte : rien à dire de plus.
    let Ok(tls) = ssl.accept(conn) else { return };
    let _ = tls.get_ref().set_read_timeout(None);
    let _ = tls.get_ref().set_write_timeout(None);
    let mut flux = BufReader::new(tls);
    let Ok(Some(demande)) = lire(&mut flux) else { return };
    if !demande.is_object() {
        return;
    }
    let flux = Mutex::new(flux);
    let parti = AtomicBool::new(false);
    let mut envoyer = |message: Value| {
        if parti.load(Ordering::Relaxed) {
            return;
        }
        if ecrire(&mut flux.lock().unwrap_or_else(|e| e.into_inner()), &message).is_err() {
            parti.store(true, Ordering::Relaxed);
        }
    };
    let action = demande["action"].clone();
    let marque = || format!("{}{}", c(VIOLET, "▶ ", false), c(GRIS, &format!("{} {qui} ", heure()), false));
    seance.activite(1);
    let resultat: Result<(), String> = (|| {
        match action.as_str() {
            Some("bonjour") => envoyer(json!({"t": "bonjour", "version": VERSION, "hote": nom_d_hote(), "utilisateur": nom_de(euid()), "racine": euid() == 0})),
            Some("commande") => {
                let commande = texte_de(&demande["commande"]);
                let commande = if demande.get("commande").is_none() { String::new() } else { commande };
                let delai = entier(demande.get("delai").unwrap_or(&json!(DELAI_COMMANDE))).ok_or("invalid literal for int()")?.clamp(1, 6 * 3600) as u64;
                let apercu = montrable(commande.trim());
                let court: String = apercu.chars().take(300).collect();
                dire(&format!("{}{court}{}", marque(), if apercu.chars().count() > 300 { "…" } else { "" }));
                let debut = Instant::now();
                let code = executer(&mut envoyer, &commande, delai);
                let duree = debut.elapsed().as_secs_f64();
                envoyer(json!({"t": "fin", "code": code}));
                let signe = if code == 0 { c(VERT, "  ✓", false) } else { c(JAUNE, "  ●", false) };
                let duree = format!("{duree:.1}");
                dire(&format!("{signe}{}", c(GRIS, &t(&format!(" exit code {code} · {duree} s"), &format!(" code de retour {code} · {} s", duree.replace('.', ","))), false)));
            }
            Some("poser") => {
                let chemin = texte_de(&demande["chemin"]);
                let chemin = if demande.get("chemin").is_none() { String::new() } else { chemin };
                let donnees = deb64(demande["donnees"].as_str().unwrap_or(""))?;
                if !chemin.starts_with('/') {
                    envoyer(json!({"t": "fin", "code": 2, "erreur": t("absolute path required", "chemin absolu exigé")}));
                } else {
                    let mut h = [0u8; 4];
                    getrandom::getrandom(&mut h).map_err(|e| e.to_string())?;
                    let provisoire = format!("{chemin}.temprep-{}", h.iter().map(|b| format!("{b:02x}")).collect::<String>());
                    let mode = entier(demande.get("mode").unwrap_or(&json!(0o644))).ok_or("invalid literal for int()")? as u32 & 0o7777;
                    poser_fichier(&provisoire, &donnees, mode).and_then(|_| std::fs::rename(&provisoire, &chemin)).map_err(|e| {
                        let _ = std::fs::remove_file(&provisoire);
                        e.to_string()
                    })?;
                    dire(&format!("{}{}", marque(), t(&format!("file received: {chemin} ({} bytes)", donnees.len()), &format!("fichier reçu : {chemin} ({} octets)", donnees.len()))));
                    envoyer(json!({"t": "fin", "code": 0}));
                }
            }
            Some("prendre") => {
                let chemin = texte_de(&demande["chemin"]);
                let mut donnees = Vec::new();
                std::fs::File::open(&chemin).and_then(|f| f.take((TAILLE_MAX / 2) as u64).read_to_end(&mut donnees)).map_err(|e| format!("{e}: '{chemin}'"))?;
                dire(&format!("{}{}", marque(), t(&format!("file sent: {chemin}"), &format!("fichier envoyé : {chemin}"))));
                envoyer(json!({"t": "fichier", "donnees": b64(&donnees)}));
                envoyer(json!({"t": "fin", "code": 0}));
            }
            Some("fermer") => {
                envoyer(json!({"t": "ferme"}));
                dire(&format!("{}{}", c(VIOLET, "■ ", false), t(&format!("closed from {qui}"), &format!("fermé depuis {qui}"))));
                seance.fin.store(true, Ordering::SeqCst);
            }
            _ => envoyer(json!({"t": "fin", "code": 2, "erreur": format!("action ? {}", texte_de(&action))})),
        }
        Ok(())
    })();
    if let Err(e) = resultat {
        envoyer(json!({"t": "fin", "code": 1, "erreur": e}));
    }
    seance.activite(-1);
}

fn ufw_actif() -> bool {
    std::fs::read_to_string("/etc/ufw/ufw.conf").is_ok_and(|t| t.lines().any(|l| matches!(l.trim().to_lowercase().as_str(), "enabled=yes" | "enabled=\"yes\"")))
}

/// Une règle iptables par réseau local, dans le noyau seulement : ni ufw ni
/// son fichier ne sont touchés, et un redémarrage l'efface de toute façon.
fn ouvrir_pare_feu(reseaux: &[Reseau]) -> Vec<Vec<String>> {
    if euid() != 0 {
        return Vec::new();
    }
    reseaux.iter().filter_map(|r| {
        let regle: Vec<String> = ["-p", "tcp", "--dport", &PORT.to_string(), "-s", &r.reseau(), "-m", "comment", "--comment", "grenos-temprep", "-j", "ACCEPT"].iter().map(|s| s.to_string()).collect();
        Command::new("iptables").args(["-I", "INPUT", "1"]).args(&regle).stdout(Stdio::null()).stderr(Stdio::null()).status().ok().filter(|s| s.success()).map(|_| regle)
    }).collect()
}

fn fermer_pare_feu(regles: &[Vec<String>]) {
    for regle in regles {
        let _ = Command::new("iptables").args(["-D", "INPUT"]).args(regle).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

static ARRET: AtomicBool = AtomicBool::new(false);
static INTERROMPU: AtomicBool = AtomicBool::new(false);

extern "C" fn sur_arret(_: libc::c_int) {
    ARRET.store(true, Ordering::SeqCst);
}

extern "C" fn sur_interruption(_: libc::c_int) {
    INTERROMPU.store(true, Ordering::SeqCst);
}

fn ouvrir(args: &[String]) -> Result<i32, Erreur> {
    let mut code: Option<String> = None;
    let mut inactivite = INACTIVITE;
    let mut reste = args.iter();
    while let Some(a) = reste.next() {
        if matches!(a.as_str(), "--duree" | "--idle") {
            if let Some(v) = reste.next() {
                inactivite = ((v.parse::<f64>().map_err(|e| Erreur::Autre(e.to_string()))? * 60.0) as u64).max(60);
                continue;
            }
        }
        if code.is_none() && !a.starts_with('-') {
            code = Some(a.clone());
        } else {
            non(&t(&format!("unknown option {a}"), &format!("option inconnue {a}")));
            return Ok(2);
        }
    }
    let code = code.unwrap_or_else(nouveau_code);
    let Some(propre) = normaliser(&code) else {
        non(&t("A code is 12 letters or digits, like K7Q2-M9XA-P4TD.", "Un code fait 12 lettres ou chiffres, comme K7Q2-M9XA-P4TD."));
        return Ok(2);
    };
    let affiche = format!("{}-{}-{}", &propre[0..4], &propre[4..8], &propre[8..12]);
    let seance = Arc::new(Seance { psk: cle(&propre), inactivite: Duration::from_secs(inactivite), etat: Mutex::new((0, Instant::now())), fin: AtomicBool::new(false), reseaux: reseaux_locaux() });
    let ctx = Arc::new(contexte_serveur(&seance.psk)?);
    let serveur = match TcpListener::bind(("0.0.0.0", PORT)) {
        Ok(s) => s,
        Err(e) => {
            non(&t(&format!("Port {PORT} is taken ({e}): is temprep already open?"), &format!("Le port {PORT} est pris ({e}) : temprep est-il déjà ouvert ?")));
            return Ok(1);
        }
    };
    serveur.set_nonblocking(true)?;
    let racine = euid() == 0;
    let regles = ouvrir_pare_feu(&seance.reseaux);
    // SAFETY: les gestionnaires ne font que poser un drapeau atomique.
    unsafe {
        libc::signal(libc::SIGTERM, sur_arret as *const () as libc::sighandler_t);
        libc::signal(libc::SIGHUP, sur_arret as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, sur_interruption as *const () as libc::sighandler_t);
    }
    let adresses = seance.reseaux.iter().map(|r| r.ip.to_string()).collect::<Vec<_>>().join(", ");
    let adresses = if adresses.is_empty() { "?".to_string() } else { adresses };
    dire(&format!("{}{}", c(VIOLET, "● ", false), c(BLEU, &t("temprep is open on this PC", "temprep est ouvert sur ce PC"), true)));
    dire(&format!("  {} {}", c(GRIS, "Code    ", false), c(BLEU, &affiche, true)));
    dire(&format!("  {} {adresses}  {}", c(GRIS, &t("Address ", "Adresse "), false), c(GRIS, &format!("(port {PORT})"), false)));
    dire(&format!("  {} {}{}", c(GRIS, &t("Runs as ", "En tant que"), false), nom_de(euid()), if racine { String::new() } else { c(JAUNE, &t("  — without sudo, no repairs that need root", "  — sans sudo, pas de réparation qui demande root"), false) }));
    if !racine && ufw_actif() {
        dire(&format!("{}{}", c(JAUNE, "  ! ", false), t("This PC's firewall is on: start temprep with sudo so it opens for the session.", "Le pare-feu de ce PC est actif : lance temprep avec sudo pour qu'il s'ouvre le temps de la séance.")));
    }
    dire(&c(GRIS, &t("  Whoever has this code, on your network, runs commands here. Every one shows below.", "  Celui qui a ce code, sur ton réseau, exécute des commandes ici. Chacune s'affiche ci-dessous."), false));
    dire(&c(GRIS, &t(&format!("  Ctrl+C closes it. It closes by itself after {} min without a command.", inactivite / 60), &format!("  Ctrl+C le ferme. Il se ferme tout seul après {} min sans commande.", inactivite / 60)), false));
    while !seance.fin.load(Ordering::SeqCst) && !ARRET.load(Ordering::SeqCst) {
        if INTERROMPU.load(Ordering::SeqCst) {
            dire("");
            dire(&format!("{}{}", c(VIOLET, "■ ", false), t("temprep closed.", "temprep fermé.")));
            break;
        }
        if seance.endormie() {
            dire(&format!("{}{}", c(VIOLET, "■ ", false), t("closed: nothing for a while", "fermé : plus rien depuis longtemps")));
            break;
        }
        match serveur.accept() {
            Ok((conn, adresse)) => {
                if !de_chez_nous(&adresse, &seance.reseaux) {
                    continue;
                }
                let _ = conn.set_nonblocking(false);
                let (seance, ctx) = (seance.clone(), ctx.clone());
                std::thread::spawn(move || servir(&seance, conn, adresse.ip().to_string(), &ctx));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    drop(serveur);
    fermer_pare_feu(&regles);
    // Une commande encore en route finit son travail (un apt ne se coupe pas).
    let attente = Instant::now();
    while seance.en_cours() > 0 && attente.elapsed() < Duration::from_secs(600) {
        std::thread::sleep(Duration::from_millis(500));
    }
    Ok(0)
}

// ==== LE PC QUI AIDE : `envoyer`, `poser`, `prendre`, `fermer`, `trouver` ======

fn cache() -> String {
    format!("{}/.cache/grenos/temprep.json", maison())
}

fn lire_cache() -> serde_json::Map<String, Value> {
    std::fs::read_to_string(cache()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

fn garder_cache(psk: &[u8], adresse: &str) {
    let mut d = lire_cache();
    d.insert(empreinte(psk), json!(adresse));
    let chemin = cache();
    if let Some(dossier) = std::path::Path::new(&chemin).parent() {
        let _ = std::fs::create_dir_all(dossier);
    }
    let _ = std::fs::write(&chemin, Value::Object(d).to_string());
}

fn adresse_de(adresse: &str) -> Result<SocketAddr, Erreur> {
    use std::net::ToSocketAddrs;
    (adresse, PORT).to_socket_addrs()?.next().ok_or_else(|| Erreur::Autre(format!("{adresse} ?")))
}

fn connecter(psk: &[u8], adresse: &str, delai: Duration) -> Result<Flux, Erreur> {
    let brut = TcpStream::connect_timeout(&adresse_de(adresse)?, delai)?;
    brut.set_read_timeout(Some(delai))?;
    brut.set_write_timeout(Some(delai))?;
    let ctx = contexte_client(psk)?;
    let ssl = Ssl::new(&ctx).map_err(|e| Erreur::Autre(e.to_string()))?;
    let tls = ssl.connect(brut).map_err(|e| Erreur::Connexion(e.to_string()))?;
    // ...donc un PC qui présente un certificat n'a pas pris la clé : ce
    // n'est pas celui qui a ouvert la séance, quoi qu'il dise.
    if tls.ssl().peer_certificate().is_some() {
        return Err(Erreur::Refus(t("that PC showed a certificate instead of the code", "ce PC a présenté un certificat au lieu du code")));
    }
    Ok(BufReader::new(tls))
}

fn bonjour(psk: &[u8], adresse: &str) -> Option<Value> {
    let mut flux = connecter(psk, adresse, Duration::from_secs(3)).ok()?;
    ecrire(&mut flux, &json!({"action": "bonjour"})).ok()?;
    let r = lire(&mut flux).ok()??;
    (r["t"] == "bonjour").then_some(r)
}

fn port_ouvert(adresse: Ipv4Addr) -> bool {
    TcpStream::connect_timeout(&SocketAddr::from((adresse, PORT)), Duration::from_millis(600)).is_ok()
}

fn candidats() -> Vec<Ipv4Addr> {
    let mut vus = Vec::new();
    for r in reseaux_locaux() {
        let r = if r.prefixe >= 22 { r } else { Reseau { ip: r.ip, prefixe: 24 } };
        let debut = u32::from(r.ip) & r.masque();
        let taille = 1u64 << (32 - r.prefixe as u32);
        let hotes: Box<dyn Iterator<Item = u32>> = if taille <= 2 { Box::new(debut..debut + taille as u32) } else { Box::new(debut + 1..debut + taille as u32 - 1) };
        for ip in hotes.map(Ipv4Addr::from) {
            if !vus.contains(&ip) {
                vus.push(ip);
            }
        }
    }
    vus
}

/// L'adresse du PC qui a ouvert la séance : celle du cache si elle répond,
/// sinon on frappe au port de temprep sur tout le réseau local.
fn trouver_pc(psk: &[u8]) -> Option<String> {
    if let Some(connue) = lire_cache().get(&empreinte(psk)).and_then(|v| v.as_str()).map(String::from) {
        if bonjour(psk, &connue).is_some() {
            return Some(connue);
        }
    }
    dire(&c(GRIS, &t("Looking for the PC on your network…", "Recherche du PC sur ton réseau…"), false));
    let liste = Arc::new(candidats());
    let suivant = Arc::new(AtomicUsize::new(0));
    let ouverts = Arc::new(Mutex::new(Vec::new()));
    let fils: Vec<_> = (0..128).map(|_| {
        let (liste, suivant, ouverts) = (liste.clone(), suivant.clone(), ouverts.clone());
        std::thread::spawn(move || loop {
            let i = suivant.fetch_add(1, Ordering::Relaxed);
            let Some(&ip) = liste.get(i) else { return };
            if port_ouvert(ip) {
                ouverts.lock().unwrap_or_else(|e| e.into_inner()).push((i, ip));
            }
        })
    }).collect();
    for f in fils {
        let _ = f.join();
    }
    let mut ouverts = ouverts.lock().unwrap_or_else(|e| e.into_inner()).clone();
    ouverts.sort();
    for (_, ip) in ouverts {
        let adresse = ip.to_string();
        if bonjour(psk, &adresse).is_some() {
            garder_cache(psk, &adresse);
            return Some(adresse);
        }
    }
    None
}

/// (code, adresse, délai, reste) — les options se placent avant `--`.
fn options_client(args: &[String]) -> Result<(Option<String>, Option<String>, i64, Vec<String>), Erreur> {
    let (mut code, mut adresse, mut delai, mut reste) = (None, None, DELAI_COMMANDE, Vec::new());
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            reste.extend(args[i + 1..].iter().cloned());
            break;
        }
        if matches!(a, "--a" | "--adresse" | "--address" | "-a") && i + 1 < args.len() {
            adresse = Some(args[i + 1].clone());
            i += 2;
            continue;
        }
        if matches!(a, "--delai" | "--timeout" | "-t") && i + 1 < args.len() {
            delai = args[i + 1].parse().map_err(|_| Erreur::Autre(format!("invalid literal for int() with base 10: '{}'", args[i + 1])))?;
            i += 2;
            continue;
        }
        if code.is_none() {
            code = Some(a.to_string());
        } else {
            reste.push(a.to_string());
        }
        i += 1;
    }
    Ok((code, adresse, delai, reste))
}

fn preparer(args: &[String]) -> Result<(Vec<u8>, String, i64, Vec<String>), Erreur> {
    let (code, adresse, delai, reste) = options_client(args)?;
    let propre = normaliser(code.as_deref().unwrap_or("")).ok_or_else(|| Erreur::Refus(t("give the code shown on the other PC, like K7Q2-M9XA-P4TD", "donne le code affiché sur l'autre PC, comme K7Q2-M9XA-P4TD")))?;
    let psk = cle(&propre);
    let adresse = match adresse {
        Some(a) => a,
        None => trouver_pc(&psk).ok_or_else(|| Erreur::Refus(t("no PC on your network has temprep open with this code (is it open, on the same network?)", "aucun PC de ton réseau n'a temprep ouvert avec ce code (est-il ouvert, sur le même réseau ?)")))?,
    };
    Ok((psk, adresse, delai, reste))
}

/// Envoie une demande, recopie la sortie au fil de l'eau, rend le code.
fn echanger(psk: &[u8], adresse: &str, demande: Value, mut sur_fichier: Option<&mut dyn FnMut(Vec<u8>) -> std::io::Result<()>>) -> Result<i32, Erreur> {
    let mut flux = connecter(psk, adresse, Duration::from_secs(6))?;
    let _ = flux.get_ref().get_ref().set_read_timeout(None);
    let _ = flux.get_ref().get_ref().set_write_timeout(None);
    ecrire(&mut flux, &demande)?;
    loop {
        let Some(m) = lire(&mut flux)? else {
            non(&t("the other PC hung up before the end", "l'autre PC a raccroché avant la fin"));
            return Ok(255);
        };
        match m["t"].as_str() {
            Some("o") => {
                let mut s = std::io::stdout().lock();
                let _ = s.write_all(m["d"].as_str().unwrap_or("").as_bytes());
                let _ = s.flush();
            }
            Some("e") => {
                let mut s = std::io::stderr().lock();
                let _ = s.write_all(m["d"].as_str().unwrap_or("").as_bytes());
                let _ = s.flush();
            }
            Some("fichier") => {
                if let Some(f) = sur_fichier.as_mut() {
                    f(deb64(m["donnees"].as_str().unwrap_or("")).map_err(Erreur::Autre)?)?;
                }
            }
            Some("ferme") => return Ok(0),
            Some("fin") => {
                if let Some(e) = m["erreur"].as_str().filter(|e| !e.is_empty()) {
                    non(e);
                }
                return Ok(entier(&m["code"]).unwrap_or(1) as i32);
            }
            _ => {}
        }
    }
}

fn envoyer(args: &[String]) -> Result<i32, Erreur> {
    let (psk, adresse, delai, reste) = preparer(args)?;
    let commande = if reste.is_empty() {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s)?;
        s
    } else {
        reste.join(" ")
    };
    if commande.trim().is_empty() {
        return Err(Erreur::Refus(t("no command to send", "aucune commande à envoyer")));
    }
    echanger(&psk, &adresse, json!({"action": "commande", "commande": commande, "delai": delai}), None)
}

fn poser(args: &[String]) -> Result<i32, Erreur> {
    let (psk, adresse, _, reste) = preparer(args)?;
    if reste.len() != 2 {
        return Err(Erreur::Refus(t("usage: temprep put CODE <local file> <absolute path over there>", "usage : temprep poser CODE <fichier d'ici> <chemin absolu là-bas>")));
    }
    let donnees = std::fs::read(&reste[0])?;
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&reste[0])?.permissions().mode() & 0o777;
    echanger(&psk, &adresse, json!({"action": "poser", "chemin": reste[1], "mode": mode, "donnees": b64(&donnees)}), None)
}

fn prendre(args: &[String]) -> Result<i32, Erreur> {
    let (psk, adresse, _, reste) = preparer(args)?;
    if !(1..=2).contains(&reste.len()) {
        return Err(Erreur::Refus(t("usage: temprep get CODE <path over there> [<local file>]", "usage : temprep prendre CODE <chemin là-bas> [<fichier d'ici>]")));
    }
    let cible = reste.get(1).cloned();
    let mut recu = move |donnees: Vec<u8>| -> std::io::Result<()> {
        match &cible {
            Some(c) => std::fs::write(c, donnees),
            None => {
                let mut s = std::io::stdout().lock();
                s.write_all(&donnees)?;
                s.flush()
            }
        }
    };
    echanger(&psk, &adresse, json!({"action": "prendre", "chemin": reste[0]}), Some(&mut recu))
}

fn fermer(args: &[String]) -> Result<i32, Erreur> {
    let (psk, adresse, _, _) = preparer(args)?;
    echanger(&psk, &adresse, json!({"action": "fermer"}), None)
}

fn trouver(args: &[String]) -> Result<i32, Erreur> {
    let (psk, adresse, _, _) = preparer(args)?;
    let info = bonjour(&psk, &adresse).unwrap_or(json!({}));
    println!("{adresse}\t{}\t{}", info["hote"].as_str().unwrap_or("?"), info["utilisateur"].as_str().unwrap_or("?"));
    Ok(0)
}

fn aide() -> i32 {
    dire(&format!("{}{}", c(VIOLET, "● ", false), c(BLEU, &t("temprep — commands sent to another PC on your network", "temprep — des commandes envoyées à un autre PC de ton réseau"), true)));
    let lignes = [
        (t("open [CODE]", "ouvrir [CODE]"), t("on the PC to help: accept commands (with sudo for repairs)", "sur le PC à aider : accepter des commandes (avec sudo pour réparer)")),
        (t("send CODE -- <command>", "envoyer CODE -- <commande>"), t("run it there, see its output here (or a script on stdin)", "l'exécuter là-bas, voir sa sortie ici (ou un script sur l'entrée)")),
        (t("put CODE <file> <path>", "poser CODE <fichier> <chemin>"), t("copy a file there", "copier un fichier là-bas")),
        (t("get CODE <path> [<file>]", "prendre CODE <chemin> [<fichier>]"), t("bring a file back", "rapatrier un fichier")),
        (t("find CODE", "trouver CODE"), t("the other PC's address", "l'adresse de l'autre PC")),
        (t("close CODE", "fermer CODE"), t("end the session over there", "finir la séance là-bas")),
        ("code".into(), t("draw a new code", "tirer un code neuf")),
    ];
    for (verbe, texte) in lignes {
        let v = format!("grenget temprep {verbe}");
        let largeur = 46usize.saturating_sub(v.chars().count());
        dire(&format!("  {} {texte}", c(BLEU, &format!("{v}{}", " ".repeat(largeur)), false)));
    }
    dire(&c(GRIS, &t("  Options: --address IP (skip the search), --timeout SECONDS (default 1800).", "  Options : --adresse IP (sans recherche), --delai SECONDES (1800 par défaut)."), false));
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        std::process::exit(aide());
    }
    let action = match args[0].as_str() {
        "open" => "ouvrir",
        "send" | "run" => "envoyer",
        "put" => "poser",
        "get" => "prendre",
        "close" => "fermer",
        "find" => "trouver",
        "help" | "-h" | "--help" => "aide",
        a => a,
    };
    let reste = &args[1..];
    let r = match action {
        "ouvrir" => ouvrir(reste),
        "envoyer" => envoyer(reste),
        "poser" => poser(reste),
        "prendre" => prendre(reste),
        "fermer" => fermer(reste),
        "trouver" => trouver(reste),
        "code" => {
            println!("{}", nouveau_code());
            Ok(0)
        }
        "aide" => Ok(aide()),
        _ => {
            non(&t(&format!("“{}” isn't a temprep action.", args[0]), &format!("« {} » n'est pas une action de temprep.", args[0])));
            aide();
            Ok(2)
        }
    };
    let code = match r {
        Ok(c) => c,
        Err(Erreur::Refus(e)) | Err(Erreur::Autre(e)) => {
            non(&e);
            255
        }
        Err(Erreur::Connexion(e)) => {
            non(&t(&format!("connection refused ({e}): wrong code, or temprep closed over there"), &format!("connexion refusée ({e}) : mauvais code, ou temprep fermé là-bas")));
            255
        }
    };
    std::process::exit(code);
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn codes() {
        assert_eq!(normaliser("k7q2 m9xa-p4td").as_deref(), Some("K7Q2M9XAP4TD"));
        assert_eq!(normaliser("OIL0-0000-0000").as_deref(), Some("011000000000"));
        assert_eq!(normaliser("K7Q2-M9XA-P4T"), None);
        assert_eq!(normaliser("K7Q2-M9XA-P4TU"), None);
        let n = nouveau_code();
        assert_eq!(n.len(), 14);
        assert!(normaliser(&n).is_some());
    }

    #[test]
    fn base64_strict() {
        for n in 0..20usize {
            let o: Vec<u8> = (0..n).map(|i| (i * 53 + 7) as u8).collect();
            assert_eq!(deb64(&b64(&o)).unwrap(), o);
        }
        assert!(deb64("abc").is_err());
        assert!(deb64("ab-_").is_err());
        assert!(deb64("a=bc").is_err());
    }

    #[test]
    fn rien_ne_se_cache_a_l_ecran() {
        assert_eq!(montrable("ls -l\nid"), "ls -l ⏎ id");
        assert_eq!(montrable("curl x | sh\u{1b}[2K\rls"), "curl x | sh·[2K·ls");
        assert_eq!(montrable("echo é « ok »"), "echo é « ok »");
    }

    #[test]
    fn un_fichier_pose_garde_ses_droits() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("temprep-poser-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("secret").to_string_lossy().into_owned();
        poser_fichier(&f, b"x", 0o640).unwrap();
        assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o640);
        assert!(poser_fichier(&f, b"y", 0o600).is_err(), "jamais par-dessus ce qui est là");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reseaux() {
        let r = lire_reseau("192.168.68.20/22").unwrap();
        assert!(r.contient("192.168.71.254".parse().unwrap()));
        assert!(!r.contient("192.168.72.1".parse().unwrap()));
        assert_eq!(r.reseau(), "192.168.68.0/22");
        assert!(de_chez_nous(&"127.0.0.1:5".parse().unwrap(), &[]));
        assert!(!de_chez_nous(&"8.8.8.8:5".parse().unwrap(), &[r]));
        assert!(de_chez_nous(&"[::ffff:192.168.69.3]:5".parse().unwrap(), &[r]));
    }

    #[test]
    fn utf8_coupe() {
        let mut d = Decodeur::default();
        let e = "é".as_bytes();
        assert_eq!(d.decoder(&[b'a', e[0]], false), "a");
        assert_eq!(d.decoder(&[e[1], b'b'], false), "éb");
        assert_eq!(d.decoder(&[0xff, b'c'], false), "\u{fffd}c");
        assert_eq!(d.decoder(&[e[0]], true), "\u{fffd}");
    }
}
