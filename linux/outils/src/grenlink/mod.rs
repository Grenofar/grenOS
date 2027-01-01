//! GrenLink côté PC (16 décembre) : le compagnon de l'app iPhone GrenLink.
//!
//! ÉTEINT PAR DÉFAUT (1er janvier 2027) : aucun port ne s'ouvre avant que la
//! personne l'allume dans la fenêtre GrenLink.
//!
//! Un service de la session (`grenos-grenlink`, lancé par grenos-session)
//! écoute sur le port 53317, en https (certificat fabriqué sur la machine) et
//! en http, selon ce que l'autre ouvre :
//!
//! - **recevoir des fichiers et des messages** : le protocole ouvert
//!   LocalSend v2 (`/api/localsend/v2/…`). Un téléphone appairé qui présente
//!   son jeton envoie sans qu'on demande ; celui qui n'a que son empreinte, si
//!   la personne accepte sur le PC ; les autres appareils seulement si
//!   « Recevoir de tous » est coché. Dans Téléchargements › GrenLink.
//! - **piloter le PC** (`/api/grenos/v1/…`, https et téléphone appairé
//!   seulement) : l'état, la veille, le verrouillage, voir l'écran, et
//!   Claude Code si la fenêtre l'a permis.
//!
//! L'appairage se fait par un code à six chiffres affiché dans la fenêtre
//! GrenLink de grenOS (grenos-ui grenlink) : le téléphone le tape, reçoit un
//! jeton, et le présente ensuite à chaque demande (Authorization: Bearer).

pub mod claude;
pub mod ecran;
pub mod http;
pub mod reglages;
pub mod reseau;

use http::{Corps, Lecteur, Requete};
use openssl::asn1::Asn1Time;
use openssl::bn::BigNum;
use openssl::hash::MessageDigest;
use openssl::pkey::{PKey, Private};
use openssl::rsa::Rsa;
use openssl::ssl::{SslAcceptor, SslMethod};
use openssl::x509::{X509NameBuilder, X509};
use reglages::{lire_reglages, Reglages};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{self, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const PORT: u16 = 53317;
const BASE_LS: &str = "/api/localsend/v2";
const BASE_GRENOS: &str = "/api/grenos/v1";
/// Au-delà, les connexions neuves sont refermées : chacune tient un fil, et
/// n'importe quel appareil du réseau peut en ouvrir.
const CONNEXIONS_MAX: usize = 64;

/// Ce que le service sait pendant qu'il tourne.
pub struct Etat {
    tls: SslAcceptor,
    pub empreinte: String,
    session: Mutex<Option<SessionRecue>>,
    /// Les tours de Claude en cours : discussion → pid.
    claude: Mutex<HashMap<String, u32>>,
}

struct SessionRecue {
    id: String,
    expediteur: String,
    fichiers: HashMap<String, (String, u64)>,
    jetons: HashMap<String, String>,
    faits: Vec<String>,
    derniere: Instant,
    annulee: bool,
}

fn dire(texte: &str) {
    eprintln!("grenlink : {texte}");
}

/// Le verrou, même si un fil a paniqué en le tenant : une demande ratée ne
/// doit pas faire refuser toutes les suivantes jusqu'à la fin de la session.
fn prendre<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Une connexion en cours ; rend sa place en partant, quoi qu'il arrive.
struct Place(Arc<AtomicUsize>);

impl Place {
    fn prendre(places: &Arc<AtomicUsize>) -> Option<Place> {
        let p = Place(places.clone());
        (places.fetch_add(1, Ordering::SeqCst) < CONNEXIONS_MAX).then_some(p)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Le certificat de la machine, fabriqué au premier lancement (10 ans).
fn certificat() -> Result<(PKey<Private>, X509), String> {
    let d = reglages::dossier();
    let (cle, cert) = (d.join("cle.pem"), d.join("certificat.pem"));
    if let (Ok(c), Ok(x)) = (fs::read(&cle), fs::read(&cert)) {
        if let (Ok(c), Ok(x)) = (PKey::private_key_from_pem(&c), X509::from_pem(&x)) {
            return Ok((c, x));
        }
    }
    let e = |e: openssl::error::ErrorStack| e.to_string();
    let pkey = PKey::from_rsa(Rsa::generate(2048).map_err(e)?).map_err(e)?;
    let mut nom = X509NameBuilder::new().map_err(e)?;
    nom.append_entry_by_text("CN", "grenOS GrenLink").map_err(e)?;
    let nom = nom.build();
    let mut b = X509::builder().map_err(e)?;
    b.set_version(2).map_err(e)?;
    let serie = BigNum::from_hex_str(&reglages::hasard_hex(16)).map_err(e)?.to_asn1_integer().map_err(e)?;
    b.set_serial_number(&serie).map_err(e)?;
    b.set_subject_name(&nom).map_err(e)?;
    b.set_issuer_name(&nom).map_err(e)?;
    b.set_pubkey(&pkey).map_err(e)?;
    let (debut, fin) = (Asn1Time::days_from_now(0).map_err(e)?, Asn1Time::days_from_now(3650).map_err(e)?);
    b.set_not_before(&debut).map_err(e)?;
    b.set_not_after(&fin).map_err(e)?;
    b.sign(&pkey, MessageDigest::sha256()).map_err(e)?;
    let x = b.build();
    let pem_cle = String::from_utf8(pkey.private_key_to_pem_pkcs8().map_err(e)?).unwrap_or_default();
    let pem_cert = String::from_utf8(x.to_pem().map_err(e)?).unwrap_or_default();
    crate::commun::ecrire(&cle, &pem_cle, 0o600).map_err(|e| e.to_string())?;
    crate::commun::ecrire(&cert, &pem_cert, 0o644).map_err(|e| e.to_string())?;
    Ok((pkey, x))
}

impl Etat {
    pub fn preparer() -> Result<Arc<Etat>, String> {
        let (cle, cert) = certificat()?;
        let e = |e: openssl::error::ErrorStack| e.to_string();
        let mut a = SslAcceptor::mozilla_intermediate_v5(SslMethod::tls()).map_err(e)?;
        a.set_private_key(&cle).map_err(e)?;
        a.set_certificate(&cert).map_err(e)?;
        a.check_private_key().map_err(e)?;
        let empreinte = Sha256::digest(cert.to_der().map_err(e)?).iter().map(|o| format!("{o:02x}")).collect();
        Ok(Arc::new(Etat { tls: a.build(), empreinte, session: Mutex::new(None), claude: Mutex::new(HashMap::new()) }))
    }

    /// Comment le PC se présente (LocalSend v2).
    pub fn info(&self, https: bool) -> Value {
        json!({
            "alias": reseau::nom_machine(),
            "version": "2.1",
            "deviceModel": "grenOS",
            "deviceType": "desktop",
            "fingerprint": self.empreinte,
            "port": PORT,
            "protocol": if https { "https" } else { "http" },
            "download": false,
        })
    }
}

/// Le nom du processus de l'app LocalSend : « localsend » dans le Flatpak,
/// « localsend_app » dans le paquet .deb qu'elle publie aussi.
pub fn est_localsend(comm: &str) -> bool {
    matches!(comm.trim(), "localsend" | "localsend_app")
}

/// L'app LocalSend est-elle ouverte sur ce PC ?
pub fn localsend_ouvert() -> bool {
    let Ok(dossier) = fs::read_dir("/proc") else { return false };
    dossier.flatten().any(|e| {
        e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit())
            && fs::read_to_string(e.path().join("comm")).map(|c| est_localsend(&c)).unwrap_or(false)
    })
}

/// Écoute pour toujours, sauf pendant que l'app LocalSend est ouverte.
///
/// LE PORT 53317 EST AUSSI CELUI DE L'APP LOCALSEND (21 décembre). Grenofar :
/// « y a un problème avec LocalSend ». Ce service démarre avec la session et
/// prenait le port avant elle ; l'app ouverte ensuite n'avait plus que l'UDP :
/// « Failed to start server : Adresse déjà utilisée », dans son journal. Son
/// annonce partait quand même, avec SON empreinte ; l'iPhone se connectait au
/// port 53317, tombait sur nous et notre certificat, et refusait (« tls alert
/// certificate unknown », en boucle dans .xsession-errors). Rien n'arrivait.
///
/// On ne peut pas changer de port : l'app iPhone GrenLink cherche le PC sur
/// 53317. On cède donc la place : tant que l'app LocalSend est ouverte, le
/// port est à elle ; dès qu'elle se ferme, on le reprend. L'app met environ
/// 1,2 s entre son lancement et l'ouverture de son serveur (mesuré dans son
/// journal) ; on regarde toutes les 0,4 s. Un envoi déjà commencé continue :
/// seules les NOUVELLES connexions vont à LocalSend.
pub fn servir(etat: Arc<Etat>) -> io::Result<()> {
    let mut deja_dit = false;
    let places = Arc::new(AtomicUsize::new(0));
    let mut eteint_dit = false;
    loop {
        // Éteint : pas une écoute qui refuse, PAS d'écoute du tout.
        if !lire_reglages().est_actif() {
            if !eteint_dit {
                dire("éteint : aucun port n'est ouvert");
                eteint_dit = true;
            }
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        eteint_dit = false;
        if localsend_ouvert() {
            if !deja_dit {
                dire(&format!("l'app LocalSend est ouverte : le port {PORT} est à elle"));
                deja_dit = true;
            }
            std::thread::sleep(Duration::from_millis(400));
            continue;
        }
        let ecoute = match TcpListener::bind(("0.0.0.0", PORT)) {
            Ok(e) => e,
            // Pris par quelqu'un d'autre, ou par LocalSend qui se ferme à
            // peine : on réessaie, au lieu de quitter et d'être relancé en
            // boucle par grenos-veilleur.
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
                if !deja_dit {
                    dire(&format!("le port {PORT} est pris, j'attends qu'il se libère"));
                    deja_dit = true;
                }
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
            Err(e) => return Err(e),
        };
        ecoute.set_nonblocking(true)?;
        dire(&format!("pret sur le port {PORT}"));
        deja_dit = false;
        let mut regarde = Instant::now();
        loop {
            match ecoute.accept() {
                Ok((c, _)) => {
                    // Une connexion acceptée par une écoute non bloquante doit
                    // redevenir bloquante : tout le reste lit et écrit en
                    // attendant, avec ses propres délais.
                    if c.set_nonblocking(false).is_err() {
                        continue;
                    }
                    let Some(place) = Place::prendre(&places) else { continue };
                    let etat = etat.clone();
                    std::thread::spawn(move || {
                        let _place = place;
                        if let Err(e) = connexion(c, &etat) {
                            if e.kind() != io::ErrorKind::UnexpectedEof && e.kind() != io::ErrorKind::BrokenPipe {
                                dire(&format!("connexion : {e}"));
                            }
                        }
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if regarde.elapsed() >= Duration::from_millis(400) {
                        regarde = Instant::now();
                        if localsend_ouvert() || !lire_reglages().est_actif() {
                            break;
                        }
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(40)),
            }
        }
        // L'écoute est fermée ici, en sortant de la boucle : le port est libre.
    }
}

fn connexion(tcp: TcpStream, etat: &Etat) -> io::Result<()> {
    tcp.set_read_timeout(Some(Duration::from_secs(60)))?;
    tcp.set_write_timeout(Some(Duration::from_secs(60)))?;
    let mut ip = tcp.peer_addr()?.ip().to_string();
    if let Some(v4) = ip.strip_prefix("::ffff:") {
        ip = v4.to_string();
    }
    let mut premier = [0u8; 1];
    if tcp.peek(&mut premier)? == 0 {
        return Ok(());
    }
    // 0x16 : une poignée de main TLS. Sinon, du http en clair.
    let tls = premier[0] == 0x16;
    let flux: Box<dyn http::Flux> = if tls {
        Box::new(etat.tls.accept(tcp).map_err(|e| io::Error::other(e.to_string()))?)
    } else {
        Box::new(tcp)
    };
    let mut lecteur: Lecteur = BufReader::with_capacity(64 * 1024, flux);
    let requete = match http::lire_tete(&mut lecteur, ip, tls) {
        Ok(r) => r,
        Err(_) => return http::repondre(lecteur.get_mut(), 400, "text/plain", b""),
    };
    router(&requete, &mut lecteur, etat)
}

/// Cette demande vient-elle d'une page web ? Un navigateur le dit lui-même
/// (« Origin »), et aucune app LocalSend ni GrenLink ne l'envoie.
///
/// 26 décembre. Une page ouverte sur ce PC peut écrire à 127.0.0.1 sans rien
/// demander : avec « Recevoir de tous », n'importe quel site pouvait afficher de
/// faux messages et déposer des fichiers dans Téléchargements.
fn d_une_page_web(r: &Requete) -> bool {
    r.entetes.contains_key("origin") || r.entetes.contains_key("sec-fetch-site")
}

fn router(r: &Requete, l: &mut Lecteur, etat: &Etat) -> io::Result<()> {
    if d_une_page_web(r) {
        return http::repondre(l.get_mut(), 403, "", b"");
    }
    if let Some(route) = r.chemin.strip_prefix(BASE_LS) {
        return match (r.methode.as_str(), route) {
            ("GET" | "POST", "/info") => http::json(l.get_mut(), 200, &etat.info(r.tls)),
            ("POST", "/register") => {
                let _ = Corps::new(l, r).tout(64 * 1024);
                http::json(l.get_mut(), 200, &etat.info(r.tls))
            }
            ("POST", "/prepare-upload") => preparer_envoi(r, l, etat),
            ("POST", "/upload") => recevoir_fichier(r, l, etat),
            ("POST", "/cancel") => {
                if let Some(s) = prendre(&etat.session).as_mut() {
                    if r.query.get("sessionId") == Some(&s.id) {
                        s.annulee = true;
                    }
                }
                http::repondre(l.get_mut(), 200, "", b"")
            }
            _ => http::repondre(l.get_mut(), 404, "", b""),
        };
    }
    if let Some(route) = r.chemin.strip_prefix(BASE_GRENOS) {
        return grenos(route, r, l, etat);
    }
    http::repondre(l.get_mut(), 404, "", b"")
}

// ---------------------------------------------------------------------------
// Recevoir des fichiers

/// Téléchargements › GrenLink (le dossier XDG de la personne, en français ou non).
pub fn dossier_recus() -> PathBuf {
    let m = crate::commun::maison();
    let dirs = crate::commun::lire(m.join(".config/user-dirs.dirs"));
    let telechargements = dirs
        .lines()
        .find_map(|l| l.strip_prefix("XDG_DOWNLOAD_DIR="))
        .map(|v| v.trim().trim_matches('"').replace("$HOME", &m.to_string_lossy()))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(|| if m.join("Téléchargements").is_dir() { m.join("Téléchargements") } else { m.join("Downloads") });
    telechargements.join("GrenLink")
}

/// Un nom libre : « photo.jpg », puis « photo (2).jpg »… créé tout de suite.
pub fn reserver(dossier: &Path, propose: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dossier)?;
    let nom = Path::new(propose).file_name().and_then(|n| n.to_str()).unwrap_or("").trim().to_string();
    let nom = if nom.is_empty() || nom == "." || nom == ".." { "fichier".to_string() } else { nom };
    let p = Path::new(&nom);
    let base = p.file_stem().and_then(|s| s.to_str()).unwrap_or("fichier").to_string();
    let ext = p.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    for n in 1..10_000 {
        let candidat = if n == 1 { dossier.join(&nom) } else { dossier.join(format!("{base} ({n}){ext}")) };
        match fs::OpenOptions::new().write(true).create_new(true).open(&candidat) {
            Ok(_) => return Ok(candidat),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("trop de fichiers du même nom"))
}

/// Le corps d'une notification est du balisage : « 2 < 3 » le coupait, et un
/// appareil pouvait y glisser un lien.
fn sans_balises(texte: &str) -> String {
    texte.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn notifier(titre: &str, texte: &str) {
    // « -- » : un message qui commence par un tiret n'est pas une option.
    crate::commun::lancer_sans_attendre(
        Command::new("notify-send")
            .args(["--app-name=GrenLink", "--icon=grenos-grenlink", "--", titre, &sans_balises(texte)])
            .stdout(Stdio::null())
            .stderr(Stdio::null()),
    );
}

/// Le nom qu'un appareil se donne, tel qu'on peut l'écrire dans un journal ou
/// une notification : une ligne, soixante signes.
fn nom_affichable(nom: &str) -> String {
    let n: String = nom.chars().filter(|c| !c.is_control()).take(60).collect();
    if n.trim().is_empty() { "Un appareil".into() } else { n }
}

#[derive(Debug, PartialEq)]
enum Envoi {
    Permis,
    ADemander,
    Refuse,
}

/// Qui envoie, et avec quelle preuve (1er janvier 2027).
///
/// L'EMPREINTE N'EST PAS UNE PREUVE : un téléphone la dit lui-même, en clair, à
/// tout le réseau. N'importe qui pouvait la recopier et déposer des fichiers
/// sur ce PC sans que personne ne voie rien. Le jeton reçu à l'appairage, lui,
/// ne se devine pas. L'app iPhone ne l'envoie pas encore avec ses fichiers : en
/// attendant, le PC demande.
fn qui_envoie(reg: &Reglages, empreinte: &str, jeton: Option<&str>) -> Envoi {
    if reg.tous || jeton.is_some_and(|j| reglages::telephone_du_jeton(reg, j).is_some()) {
        Envoi::Permis
    } else if !empreinte.is_empty() && reg.telephones.iter().any(|t| t.empreinte == empreinte) {
        Envoi::ADemander
    } else {
        Envoi::Refuse
    }
}

/// Le jeton, seulement s'il est arrivé chiffré.
fn jeton_presente(r: &Requete) -> Option<&str> {
    r.entetes.get("authorization").filter(|_| r.tls).and_then(|a| a.strip_prefix("Bearer "))
}

enum Accord {
    Oui,
    Non,
    Occupe,
}

/// Après un refus, le même appareil ne redemande pas avant ce délai : sinon il
/// remplirait l'écran de questions jusqu'à ce qu'on clique par lassitude.
const SILENCE: Duration = Duration::from_secs(300);

static QUESTION: Mutex<()> = Mutex::new(());
static REFUS: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

/// A-t-il été refusé il y a peu ? Les vieux refus s'oublient au passage.
fn encore_refuse(refus: &mut HashMap<String, Instant>, ip: &str, maintenant: Instant) -> bool {
    refus.retain(|_, quand| maintenant.duration_since(*quand) < SILENCE);
    refus.contains_key(ip)
}

/// « Léa veut t'envoyer 3 fichiers » : un clic reçoit, le silence refuse. Une
/// seule question à la fois.
fn demander_accord(ip: &str, expediteur: &str, combien: usize) -> Accord {
    let Ok(_une_seule) = QUESTION.try_lock() else { return Accord::Occupe };
    if encore_refuse(prendre(&REFUS).get_or_insert_with(HashMap::new), ip, Instant::now()) {
        return Accord::Non;
    }
    let quoi = if combien > 1 { format!("{combien} fichiers") } else { "un fichier".into() };
    let sortie = Command::new("timeout")
        .args(["40", "notify-send", "--app-name=GrenLink", "--icon=grenos-grenlink", "--urgency=critical", "--expire-time=30000",
               "--action=recevoir=Recevoir", "--", &format!("{expediteur} veut t'envoyer {quoi}"),
               "Clique ici pour recevoir. Si ce n'est pas toi, ne fais rien."])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    if sortie.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "recevoir") {
        return Accord::Oui;
    }
    prendre(&REFUS).get_or_insert_with(HashMap::new).insert(ip.to_string(), Instant::now());
    Accord::Non
}

fn preparer_envoi(r: &Requete, l: &mut Lecteur, etat: &Etat) -> io::Result<()> {
    let corps = match Corps::new(l, r).tout(4 * 1024 * 1024) {
        Ok(c) => c,
        Err(_) => return http::repondre(l.get_mut(), 413, "", b""),
    };
    let Ok(demande) = serde_json::from_slice::<Value>(&corps) else {
        return http::repondre(l.get_mut(), 400, "", b"");
    };
    let expediteur = demande.pointer("/info/alias").and_then(Value::as_str).unwrap_or("");
    let expediteur = nom_affichable(expediteur);
    let empreinte = demande.pointer("/info/fingerprint").and_then(Value::as_str).unwrap_or("");
    let reg = lire_reglages();
    let fichiers: Vec<Value> = demande.get("files").and_then(Value::as_object).map(|o| o.values().cloned().collect()).unwrap_or_default();
    if fichiers.is_empty() {
        return http::repondre(l.get_mut(), 400, "", b"");
    }
    match qui_envoie(&reg, empreinte, jeton_presente(r)) {
        Envoi::Permis => {}
        Envoi::ADemander => match demander_accord(&r.ip, &expediteur, fichiers.len()) {
            Accord::Oui => {}
            Accord::Non => {
                dire(&format!("envoi de « {expediteur} » refusé sur le PC"));
                return http::json(l.get_mut(), 403, &json!({"message": "Refusé sur le PC."}));
            }
            Accord::Occupe => return http::repondre(l.get_mut(), 409, "", b""),
        },
        Envoi::Refuse => {
            dire(&format!("envoi de « {expediteur} » refusé : appareil non appairé"));
            return http::json(l.get_mut(), 403, &json!({"message": "Appareil non appairé : appaire-le dans GrenLink sur le PC."}));
        }
    }
    // Un message : une notification, et il est gardé dans un fichier texte.
    if fichiers.len() == 1 {
        let f = &fichiers[0];
        let type_ = f.get("fileType").and_then(Value::as_str).unwrap_or("");
        if let (true, Some(texte)) = (type_.starts_with("text/"), f.get("preview").and_then(Value::as_str)) {
            notifier(&format!("Message de {expediteur}"), texte);
            if let Ok(p) = reserver(&dossier_recus(), "Message.txt") {
                let _ = fs::write(p, texte);
            }
            return http::repondre(l.get_mut(), 204, "", b"");
        }
    }
    let mut session = prendre(&etat.session);
    if let Some(s) = session.as_ref() {
        if s.derniere.elapsed() < Duration::from_secs(60) && !s.annulee {
            // Le verrou d'abord : répondre à un appareil lent ne doit pas
            // figer l'envoi en cours d'un autre.
            drop(session);
            return http::repondre(l.get_mut(), 409, "", b"");
        }
    }
    let mut s = SessionRecue {
        id: reglages::hasard_hex(16),
        expediteur,
        fichiers: HashMap::new(),
        jetons: HashMap::new(),
        faits: Vec::new(),
        derniere: Instant::now(),
        annulee: false,
    };
    for f in &fichiers {
        let Some(id) = f.get("id").and_then(Value::as_str) else { continue };
        let nom = f.get("fileName").and_then(Value::as_str).unwrap_or("fichier").to_string();
        let taille = f.get("size").and_then(Value::as_u64).unwrap_or(0);
        s.fichiers.insert(id.to_string(), (nom, taille));
        s.jetons.insert(id.to_string(), reglages::hasard_hex(16));
    }
    let reponse = json!({"sessionId": s.id, "files": s.jetons});
    dire(&format!("{} fichier(s) acceptés de « {} »", s.fichiers.len(), s.expediteur));
    *session = Some(s);
    drop(session);
    http::json(l.get_mut(), 200, &reponse)
}

/// Ce qui reste toujours libre sur le disque : un PC plein n'ouvre plus sa
/// session, et ne se met plus à jour.
const RESERVE: u64 = 1024 * 1024 * 1024;

/// La place libre là où est ce dossier ; « beaucoup » si on ne sait pas.
fn place_libre(dossier: &Path) -> u64 {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(dossier.as_os_str().as_bytes()) else { return u64::MAX };
    // SAFETY: statvfs n'écrit que dans `s`, qui nous appartient.
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut s) == 0 { s.f_bavail as u64 * s.f_frsize as u64 } else { u64::MAX }
    }
}

fn recevoir_fichier(r: &Requete, l: &mut Lecteur, etat: &Etat) -> io::Result<()> {
    recevoir_dans(&dossier_recus(), r, l, etat)
}

fn recevoir_dans(dossier: &Path, r: &Requete, l: &mut Lecteur, etat: &Etat) -> io::Result<()> {
    let q = |k: &str| r.query.get(k).cloned().unwrap_or_default();
    let (sid, fid, jeton) = (q("sessionId"), q("fileId"), q("token"));
    let fichier = {
        let session = prendre(&etat.session);
        match session.as_ref() {
            Some(s) if s.id == sid && !s.annulee && s.jetons.get(&fid) == Some(&jeton) && !s.faits.contains(&fid) => {
                s.fichiers.get(&fid).cloned()
            }
            _ => None,
        }
    };
    let Some((nom, taille)) = fichier else { return http::repondre(l.get_mut(), 403, "", b"") };
    fs::create_dir_all(dossier)?;
    if place_libre(dossier) < RESERVE.saturating_add(taille) {
        dire("envoi refusé : le disque est presque plein");
        return http::repondre(l.get_mut(), 500, "", b"");
    }
    let chemin = reserver(dossier, &nom)?;
    let resultat = (|| -> io::Result<u64> {
        let mut f = fs::File::create(&chemin)?;
        let mut corps = Corps::new(l, r);
        let mut tampon = vec![0u8; 256 * 1024];
        let mut total = 0u64;
        loop {
            let n = io::Read::read(&mut corps, &mut tampon)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            // La taille annoncée est celle qui a été acceptée : au-delà, un
            // appareil remplirait le disque sous le nom d'une petite photo.
            if taille > 0 && total > taille {
                return Err(io::Error::other("plus grand qu'annoncé"));
            }
            f.write_all(&tampon[..n])?;
            if total % (8 * 1024 * 1024) < n as u64 {
                // Une taille non annoncée (0) est acceptée : sans ceci, un
                // appareil du réseau remplirait le disque.
                if place_libre(dossier) < RESERVE {
                    return Err(io::Error::other("le disque est presque plein"));
                }
                let mut s = prendre(&etat.session);
                match s.as_mut() {
                    Some(s) if s.id == sid && !s.annulee => s.derniere = Instant::now(),
                    _ => return Err(io::Error::other("annulé")),
                }
            }
        }
        Ok(total)
    })();
    if resultat.is_err() {
        let _ = fs::remove_file(&chemin);
        return http::repondre(l.get_mut(), 500, "", b"");
    }
    let mut session = prendre(&etat.session);
    if let Some(s) = session.as_mut().filter(|s| s.id == sid) {
        s.faits.push(fid);
        s.derniere = Instant::now();
        if s.faits.len() == s.fichiers.len() {
            let n = s.faits.len();
            notifier(
                &format!("Reçu de {}", s.expediteur),
                &format!("{n} fichier{} dans Téléchargements › GrenLink", if n > 1 { "s" } else { "" }),
            );
            *session = None;
        }
    }
    drop(session);
    http::repondre(l.get_mut(), 200, "", b"")
}

// ---------------------------------------------------------------------------
// Piloter le PC

fn grenos(route: &str, r: &Requete, l: &mut Lecteur, etat: &Etat) -> io::Result<()> {
    // Le jeton ne voyage jamais en clair.
    if !r.tls {
        return http::json(l.get_mut(), 403, &json!({"message": "https seulement"}));
    }
    if (r.methode.as_str(), route) == ("POST", "/appairer") {
        return appairer(r, l);
    }
    let reg = lire_reglages();
    let jeton = r.entetes.get("authorization").and_then(|a| a.strip_prefix("Bearer ")).unwrap_or("");
    let Some(telephone) = reglages::telephone_du_jeton(&reg, jeton) else {
        return http::json(l.get_mut(), 401, &json!({"message": "Ce téléphone n'est plus appairé avec ce PC."}));
    };
    match (r.methode.as_str(), route) {
        ("GET", "/etat") => http::json(l.get_mut(), 200, &etat_public(&reg)),
        ("POST", "/veille") => {
            dire(&format!("veille demandée par « {} »", telephone.nom));
            http::repondre(l.get_mut(), 200, "", b"")?;
            // Laisser partir la réponse avant de dormir.
            crate::commun::lancer_sans_attendre(Command::new("sh").args(["-c", "sleep 1; systemctl suspend"]));
            Ok(())
        }
        ("POST", "/verrouiller") => {
            dire(&format!("verrouillage demandé par « {} »", telephone.nom));
            let ok = Command::new("dm-tool").arg("lock").status().map(|s| s.success()).unwrap_or(false)
                || Command::new("loginctl").arg("lock-session").status().map(|s| s.success()).unwrap_or(false);
            http::repondre(l.get_mut(), if ok { 200 } else { 500 }, "", b"")
        }
        ("GET", "/ecran") => {
            let largeur = r.query.get("largeur").and_then(|v| v.parse().ok()).unwrap_or(1280u32).clamp(160, 3840);
            match ecran::capture_jpeg(largeur, 72) {
                Ok(jpeg) => http::repondre(l.get_mut(), 200, "image/jpeg", &jpeg),
                Err(e) => http::json(l.get_mut(), 503, &json!({"message": e})),
            }
        }
        (_, route) if route.starts_with("/claude") => claude_route(route, r, l, etat, &reg),
        _ => http::repondre(l.get_mut(), 404, "", b""),
    }
}

fn etat_public(reg: &Reglages) -> Value {
    let i = reseau::interface().unwrap_or_default();
    json!({
        "nom": reseau::nom_machine(),
        "mac": i.mac,
        "wifi": i.wifi,
        "reveil": reg.reveil,
        "claude": reg.claude,
        "claudeMode": reg.claude_mode,
    })
}

fn appairer(r: &Requete, l: &mut Lecteur) -> io::Result<()> {
    let corps = Corps::new(l, r).tout(64 * 1024).unwrap_or_default();
    let v: Value = serde_json::from_slice(&corps).unwrap_or(Value::Null);
    let code = v.get("code").and_then(Value::as_str).unwrap_or("");
    let empreinte = v.get("empreinte").and_then(Value::as_str).unwrap_or("");
    let nom = &nom_affichable(v.get("nom").and_then(Value::as_str).unwrap_or("Téléphone"));
    if empreinte.is_empty() || !reglages::verifier_code(code) {
        return http::json(l.get_mut(), 403, &json!({"message": "Code incorrect ou expiré. Ouvre GrenLink sur le PC pour en voir un nouveau."}));
    }
    let jeton = reglages::appairer(empreinte, nom);
    dire(&format!("« {nom} » appairé"));
    notifier("Téléphone appairé", &format!("{nom} peut maintenant piloter ce PC."));
    let mut reponse = etat_public(&lire_reglages());
    reponse["jeton"] = json!(jeton);
    http::json(l.get_mut(), 200, &reponse)
}

fn claude_route(route: &str, r: &Requete, l: &mut Lecteur, etat: &Etat, reg: &Reglages) -> io::Result<()> {
    if !reg.claude {
        return http::json(l.get_mut(), 403, &json!({"message": "Claude est désactivé dans GrenLink sur le PC."}));
    }
    let Some(programme) = claude::programme() else {
        return http::json(l.get_mut(), 503, &json!({"message": "Claude Code n'est pas installé sur le PC."}));
    };
    match (r.methode.as_str(), route) {
        ("GET", "/claude/etat") => http::json(
            l.get_mut(),
            200,
            &json!({"installe": true, "connecte": claude::connecte(&programme), "mode": reg.claude_mode}),
        ),
        ("GET", "/claude/discussions") => {
            let liste: Vec<Value> = claude::discussions(60)
                .into_iter()
                .map(|d| json!({"id": d.id, "dossier": d.dossier, "titre": d.titre, "date": d.date}))
                .collect();
            let en_cours: Vec<String> = prendre(&etat.claude).keys().cloned().collect();
            http::json(l.get_mut(), 200, &json!({"discussions": liste, "enCours": en_cours, "dossiers": claude::dossiers()}))
        }
        ("GET", "/claude/messages") => {
            let id = r.query.get("id").cloned().unwrap_or_default();
            match claude::lire_messages(&id, 300) {
                Some(m) => http::json(l.get_mut(), 200, &json!({"messages": m})),
                None => http::repondre(l.get_mut(), 404, "", b""),
            }
        }
        ("POST", "/claude/envoyer") => claude_envoyer(r, l, etat, reg, &programme),
        ("POST", "/claude/arreter") => {
            let id = r.query.get("id").cloned().unwrap_or_default();
            if let Some(pid) = prendre(&etat.claude).get(&id) {
                // SAFETY: un simple signal à un enfant que nous avons lancé.
                unsafe { libc::kill(*pid as i32, libc::SIGINT) };
            }
            http::repondre(l.get_mut(), 200, "", b"")
        }
        _ => http::repondre(l.get_mut(), 404, "", b""),
    }
}

fn claude_envoyer(r: &Requete, l: &mut Lecteur, etat: &Etat, reg: &Reglages, programme: &Path) -> io::Result<()> {
    let corps = Corps::new(l, r).tout(256 * 1024).unwrap_or_default();
    let v: Value = serde_json::from_slice(&corps).unwrap_or(Value::Null);
    let message = v.get("message").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if message.is_empty() {
        return http::repondre(l.get_mut(), 400, "", b"");
    }
    let reprise = v.get("id").and_then(Value::as_str).filter(|id| claude::id_valide(id)).map(str::to_string);
    // Le dossier : celui de la discussion reprise, ou celui choisi, ou la maison.
    let dossier = reprise
        .as_deref()
        .and_then(claude::fichier_discussion)
        .map(|p| claude::decrire(&crate::commun::lire(p)).0)
        .filter(|d| !d.is_empty())
        .or_else(|| v.get("dossier").and_then(Value::as_str).map(str::to_string))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .unwrap_or_else(crate::commun::maison);
    let mode = if reglages::MODES.contains(&reg.claude_mode.as_str()) { reg.claude_mode.clone() } else { "acceptEdits".into() };
    let mut enfant = match claude::lancer(programme, &dossier, &message, reprise.as_deref(), &mode) {
        Ok(e) => e,
        Err(e) => return http::json(l.get_mut(), 500, &json!({"message": format!("claude : {e}")})),
    };
    dire(&format!("claude : un tour dans {} ({mode})", dossier.display()));
    let pid = enfant.id();
    let cle = std::sync::Mutex::new(reprise.clone().unwrap_or_else(|| format!("nouveau-{pid}")));
    prendre(&etat.claude).insert(cle.lock().unwrap().clone(), pid);
    let mut morceaux = http::Morceaux::commencer(l.get_mut())?;
    let present = claude::suivre(&mut enfant, |e| {
        if e["type"] == "session" {
            if let Some(id) = e["id"].as_str() {
                let mut c = cle.lock().unwrap();
                let mut en_cours = prendre(&etat.claude);
                en_cours.remove(&*c);
                en_cours.insert(id.to_string(), pid);
                *c = id.to_string();
            }
        }
        morceaux.ligne(e).is_ok()
    });
    prendre(&etat.claude).remove(&*cle.lock().unwrap());
    if present {
        morceaux.finir()?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Pour la fenêtre grenOS (grenos-grenlink etat | code | regler)

/// Le service répond-il ?
pub fn service_actif() -> bool {
    TcpStream::connect_timeout(&([127, 0, 0, 1], PORT).into(), Duration::from_millis(300)).is_ok()
}

pub fn etat_fenetre() -> Value {
    let reg = lire_reglages();
    let i = reseau::interface();
    let programme = claude::programme();
    let code = reglages::code_valide()
        .map(|c| json!({"code": c.code, "reste": c.expire.saturating_sub(reglages::maintenant())}));
    json!({
        "actif": reg.est_actif(),
        "service": service_actif(),
        // Le port est alors à l'app LocalSend : le service attend qu'elle se ferme.
        "localsend": localsend_ouvert(),
        "nom": reseau::nom_machine(),
        "adresse": reseau::adresse(),
        "interface": i.as_ref().map(|i| i.nom.clone()),
        "mac": i.as_ref().map(|i| i.mac.clone()),
        "wifi": i.as_ref().map(|i| i.wifi).unwrap_or(false),
        "reveil": reg.reveil,
        "reveilPose": i.as_ref().map(reseau::reveil_pose).unwrap_or(false),
        "tous": reg.tous,
        "claude": reg.claude,
        "claudeMode": reg.claude_mode,
        "claudeInstalle": programme.is_some(),
        "claudeProgramme": programme.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "claudeConnecte": reg.claude && programme.as_deref().map(claude::connecte).unwrap_or(false),
        "telephones": reg.telephones.iter().map(|t| json!({"nom": t.nom, "empreinte": t.empreinte, "depuis": t.depuis})).collect::<Vec<_>>(),
        "code": code,
        "dossier": dossier_recus(),
    })
}

/// Change un réglage depuis la fenêtre ; renvoie un message d'erreur à montrer.
pub fn regler(cle: &str, valeur: &str) -> Result<(), String> {
    let mut reg = lire_reglages();
    let oui = matches!(valeur, "oui" | "true" | "1");
    match cle {
        "actif" => reg.actif = Some(oui),
        "tous" => reg.tous = oui,
        "claude" => reg.claude = oui,
        "claude_mode" => {
            if !reglages::MODES.contains(&valeur) {
                return Err("mode inconnu".into());
            }
            reg.claude_mode = valeur.into();
        }
        "reveil" => {
            let i = reseau::interface().ok_or("Aucune carte réseau connectée.")?;
            reseau::regler_reveil(&i, oui).map_err(|e| format!("NetworkManager a refusé : {e}"))?;
            reg.reveil = oui;
        }
        "oublier" => reg.telephones.retain(|t| t.empreinte != valeur),
        _ => return Err("réglage inconnu".into()),
    }
    reglages::ecrire_reglages(&reg).map_err(|e| e.to_string())
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn l_empreinte_ne_suffit_pas() {
        let lea = reglages::Telephone { empreinte: "emp".into(), nom: "Léa".into(), jeton: "secret".into(), depuis: 0 };
        let reg = Reglages { telephones: vec![lea], ..Reglages::default() };
        assert_eq!(qui_envoie(&reg, "emp", Some("secret")), Envoi::Permis);
        assert_eq!(qui_envoie(&reg, "emp", None), Envoi::ADemander, "une empreinte se recopie");
        assert_eq!(qui_envoie(&reg, "emp", Some("faux")), Envoi::ADemander);
        assert_eq!(qui_envoie(&reg, "autre", None), Envoi::Refuse);
        assert_eq!(qui_envoie(&reg, "", Some("")), Envoi::Refuse);
        assert_eq!(qui_envoie(&Reglages::default(), "", None), Envoi::Refuse);
        assert_eq!(qui_envoie(&Reglages { tous: true, ..Reglages::default() }, "autre", None), Envoi::Permis);
    }

    #[test]
    fn un_jeton_en_clair_ne_compte_pas() {
        let demande = |tls| {
            let brut = format!("POST {BASE_LS}/prepare-upload HTTP/1.1\r\nAuthorization: Bearer secret\r\n\r\n");
            http::lire_tete(&mut io::Cursor::new(brut.into_bytes()), "10.0.0.2".into(), tls).unwrap()
        };
        assert_eq!(jeton_presente(&demande(true)), Some("secret"));
        assert_eq!(jeton_presente(&demande(false)), None);
    }

    #[test]
    fn un_refus_se_tait_cinq_minutes() {
        let t = Instant::now();
        let mut refus = HashMap::from([("10.0.0.2".to_string(), t)]);
        assert!(encore_refuse(&mut refus, "10.0.0.2", t + Duration::from_secs(60)));
        assert!(!encore_refuse(&mut refus, "10.0.0.3", t + Duration::from_secs(60)));
        assert!(!encore_refuse(&mut refus, "10.0.0.2", t + SILENCE));
        assert!(refus.is_empty(), "les vieux refus ne s'accumulent pas");
    }

    #[test]
    fn reconnait_l_app_localsend() {
        assert!(est_localsend("localsend\n"));
        assert!(est_localsend("localsend_app"));
        assert!(!est_localsend("grenos-grenlink"));
        assert!(!est_localsend("localsend-cli"));
    }

    #[test]
    fn ce_qu_un_appareil_dit_de_lui() {
        assert_eq!(nom_affichable("iPhone de Léa"), "iPhone de Léa");
        assert_eq!(nom_affichable("a\nb\u{1b}[31m"), "ab[31m");
        assert_eq!(nom_affichable(" \n"), "Un appareil");
        assert_eq!(nom_affichable(&"é".repeat(500)).chars().count(), 60);
        assert_eq!(sans_balises("2 < 3 & <a href='x'>ici</a>"), "2 &lt; 3 &amp; &lt;a href='x'&gt;ici&lt;/a&gt;");
    }

    #[test]
    fn une_page_web_n_entre_pas() {
        let demande = |tete: &str| {
            let brut = format!("POST {BASE_LS}/prepare-upload HTTP/1.1\r\nHost: 127.0.0.1:53317\r\n{tete}\r\n");
            http::lire_tete(&mut io::Cursor::new(brut.into_bytes()), "127.0.0.1".into(), false).unwrap()
        };
        assert!(d_une_page_web(&demande("Origin: https://exemple.org\r\n")));
        assert!(d_une_page_web(&demande("origin: null\r\n")));
        assert!(d_une_page_web(&demande("Sec-Fetch-Site: cross-site\r\n")));
        assert!(!d_une_page_web(&demande("User-Agent: Dart/3.5 (dart:io)\r\n")));
    }

    #[test]
    fn la_place_libre_se_lit() {
        assert!(place_libre(Path::new("/")) < u64::MAX);
        assert_eq!(place_libre(Path::new("/n'existe pas")), u64::MAX);
    }

    #[test]
    fn les_places_se_rendent() {
        let places = Arc::new(AtomicUsize::new(0));
        let prises: Vec<_> = (0..CONNEXIONS_MAX).map(|_| Place::prendre(&places).unwrap()).collect();
        assert!(Place::prendre(&places).is_none());
        assert_eq!(places.load(Ordering::SeqCst), CONNEXIONS_MAX, "un refus rend sa place");
        drop(prises);
        assert!(Place::prendre(&places).is_some());
    }

    /// Un envoi entier, par le vrai aiguillage : (code rendu, contenu reçu).
    fn envoyer(annonce: u64, corps: &[u8]) -> (u16, Option<Vec<u8>>) {
        struct Prise(io::Cursor<Vec<u8>>, Arc<Mutex<Vec<u8>>>);
        impl io::Read for Prise {
            fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
                self.0.read(b)
            }
        }
        impl Write for Prise {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                self.1.lock().unwrap().extend_from_slice(b);
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut tls = SslAcceptor::mozilla_intermediate_v5(SslMethod::tls()).unwrap();
        tls.set_verify(openssl::ssl::SslVerifyMode::NONE);
        let etat = Etat {
            tls: tls.build(),
            empreinte: String::new(),
            session: Mutex::new(Some(SessionRecue {
                id: "s".into(),
                expediteur: "Léa".into(),
                // Deux fichiers annoncés : la session reste ouverte, et aucune
                // notification ne part pendant l'essai.
                fichiers: HashMap::from([("1".into(), ("photo.jpg".into(), annonce)), ("2".into(), ("b".into(), 1))]),
                jetons: HashMap::from([("1".into(), "j".into()), ("2".into(), "k".into())]),
                faits: Vec::new(),
                derniere: Instant::now(),
                annulee: false,
            })),
            claude: Mutex::new(HashMap::new()),
        };
        let maison = std::env::temp_dir().join(format!("grenlink-envoi-{}-{annonce}-{}", std::process::id(), corps.len()));
        let _ = fs::remove_dir_all(&maison);
        let mut brut = format!("POST {BASE_LS}/upload?sessionId=s&fileId=1&token=j HTTP/1.1\r\nContent-Length: {}\r\n\r\n", corps.len()).into_bytes();
        brut.extend_from_slice(corps);
        let sortie = Arc::new(Mutex::new(Vec::new()));
        let flux: Box<dyn http::Flux> = Box::new(Prise(io::Cursor::new(brut), sortie.clone()));
        let mut l = BufReader::new(flux);
        let r = http::lire_tete(&mut l, "10.0.0.2".into(), false).unwrap();
        recevoir_dans(&maison, &r, &mut l, &etat).unwrap();
        let rendu = String::from_utf8_lossy(&sortie.lock().unwrap()).into_owned();
        let recu = fs::read(maison.join("photo.jpg")).ok();
        let _ = fs::remove_dir_all(&maison);
        (rendu.split_whitespace().nth(1).unwrap().parse().unwrap(), recu)
    }

    #[test]
    fn la_taille_annoncee_est_tenue() {
        assert_eq!(envoyer(5, b"hello"), (200, Some(b"hello".to_vec())));
        // Plus grand qu'annoncé : refusé, et rien ne reste sur le disque.
        assert_eq!(envoyer(4, b"hello"), (500, None));
        // Taille inconnue (0) : accepté, comme avant.
        assert_eq!(envoyer(0, b"hello"), (200, Some(b"hello".to_vec())));
    }

    #[test]
    fn noms_reserves() {
        let d = std::env::temp_dir().join(format!("grenlink-recus-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let a = reserver(&d, "photo.jpg").unwrap();
        let b = reserver(&d, "photo.jpg").unwrap();
        let c = reserver(&d, "../../etc/passwd").unwrap();
        let e = reserver(&d, "..").unwrap();
        assert_eq!(a.file_name().unwrap(), "photo.jpg");
        assert_eq!(b.file_name().unwrap(), "photo (2).jpg");
        assert_eq!(c, d.join("passwd"));
        assert_eq!(e.file_name().unwrap(), "fichier");
        let _ = fs::remove_dir_all(&d);
    }
}
