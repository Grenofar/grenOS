//! /usr/lib/grenos/grenos-mcp : grenOS se laisse piloter par Claude, sur
//! cette machine seulement (20 novembre, en Rust le 10 décembre).
//!
//! Un serveur MCP (Model Context Protocol) qui parle sur son entrée et sa
//! sortie standard — JSON-RPC, une ligne par message. AUCUN port réseau. Il
//! agit avec les droits de la personne, jamais root : lancer une commande
//! bash, capturer l'écran, bouger et cliquer la souris, faire défiler, taper
//! du texte, presser des touches, lister et activer les fenêtres, ouvrir une
//! application.
//!
//! L'ARRÊT D'URGENCE : pointeur posé dans le coin en haut à gauche, et plus
//! aucune action tant que Claude n'a pas été relancé : ni souris, ni clavier,
//! ni commande, ni application (les deux dernières depuis le 26 décembre :
//! l'arrêt laissait Claude continuer à lancer des commandes). Il peut encore
//! regarder l'écran.
//!
//! LE CURSEUR DE CLAUDE (grenos-mcp-curseur) glisse jusqu'au point visé ; le
//! clic passe par le vrai pointeur, caché (XFixes), posé sur le point,
//! cliqué (XTest), puis rendu où il était : la personne ne voit pas sa souris
//! partir.
//!
//! LE CLAVIER (2 décembre) : xdotool tape avec le clavier virtuel de X,
//! « Virtual core XTEST keyboard », qui naît américain. Avant chaque frappe,
//! il reçoit la carte du vrai clavier (xkbcomp) : « sitemap.xml » n'arrive
//! plus en « site;qp<x » sur un AZERTY.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gtk::gdk;
use gtk::gdk_pixbuf::InterpType;
use gtk::prelude::*;
use serde_json::{json, Value};
use x11rb::connection::Connection;
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xinput::ConnectionExt as _;
use x11rb::protocol::xproto::ConnectionExt as _;
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

const VERSION: &str = "1.0";
const LARGEUR_MAX: i32 = 1600;
const SORTIE_MAX: usize = 30000;
const DELAI_DEFAUT: u64 = 120;

fn journal(t: &str) {
    eprintln!("grenos-mcp : {t}");
}

// ---- Retrouver la session graphique ------------------------------------------
// Claude Desktop lance ses serveurs MCP avec HOME, LOGNAME, PATH, SHELL et
// USER seulement (23 novembre) : on reprend DISPLAY et le reste dans le
// gestionnaire systemd de la personne, à défaut le premier serveur X local.

const SESSION: [&str; 7] = ["DISPLAY", "XAUTHORITY", "DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR", "XDG_SESSION_TYPE", "XDG_CURRENT_DESKTOP", "LANG"];

fn absente(v: &str) -> bool {
    std::env::var_os(v).is_none_or(|x| x.is_empty())
}

fn retrouver_session() {
    let manquantes: Vec<&str> = SESSION.iter().copied().filter(|v| absente(v)).collect();
    if manquantes.is_empty() {
        return;
    }
    if absente("XDG_RUNTIME_DIR") {
        // SAFETY: getuid ne fait que lire.
        std::env::set_var("XDG_RUNTIME_DIR", format!("/run/user/{}", unsafe { libc::getuid() }));
    }
    if let Ok(o) = Command::new("systemctl").args(["--user", "show-environment"]).stderr(Stdio::null()).output() {
        for ligne in String::from_utf8_lossy(&o.stdout).lines() {
            if let Some((nom, valeur)) = ligne.split_once('=') {
                if manquantes.contains(&nom) && !valeur.is_empty() && absente(nom) {
                    std::env::set_var(nom, valeur);
                }
            }
        }
    }
    if absente("DISPLAY") {
        let mut prises: Vec<String> = std::fs::read_dir("/tmp/.X11-unix").map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with('X')).collect()).unwrap_or_default();
        prises.sort();
        if let Some(p) = prises.first() {
            std::env::set_var("DISPLAY", format!(":{}", &p[1..]));
        }
    }
    if absente("XAUTHORITY") {
        let cookie = natif::maison().join(".Xauthority");
        if cookie.exists() {
            std::env::set_var("XAUTHORITY", cookie);
        }
    }
    let bus = std::path::PathBuf::from(std::env::var("XDG_RUNTIME_DIR").unwrap_or_default()).join("bus");
    if absente("DBUS_SESSION_BUS_ADDRESS") && bus.exists() {
        std::env::set_var("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={}", bus.display()));
    }
    journal(&format!("session retrouvee : DISPLAY={}", std::env::var("DISPLAY").unwrap_or_else(|_| "(aucun)".into())));
}

// ---- L'état du serveur --------------------------------------------------------

struct Repere {
    x: i32,
    y: i32,
    echelle: f64,
}

struct Etat {
    repere: Repere,
    arret: bool,
    x: Option<X>,
    curseur: Curseur,
    pose: HashMap<u8, (Vec<u8>, Option<Vec<u8>>)>,
}

/// X11 pour les gestes : XTest, XFixes, et les claviers (XInput 1).
struct X {
    c: RustConnection,
    racine: u32,
    cache: bool,
}

impl X {
    fn ouvrir() -> Result<X, String> {
        let (c, ecran) = x11rb::connect(None).map_err(|_| "pas d'écran X (DISPLAY absent)".to_string())?;
        let racine = c.setup().roots[ecran].root;
        // XFixes demande qu'on annonce sa version avant HideCursor.
        let _ = c.xfixes_query_version(4, 0).map(|r| r.reply());
        Ok(X { c, racine, cache: false })
    }

    fn pointeur(&self) -> Option<(i32, i32)> {
        let r = self.c.query_pointer(self.racine).ok()?.reply().ok()?;
        Some((r.root_x as i32, r.root_y as i32))
    }

    fn aller(&self, x: f64, y: f64) {
        let _ = self.c.xtest_fake_input(x11rb::protocol::xproto::MOTION_NOTIFY_EVENT, 0, 0, self.racine, x as i16, y as i16, 0);
        let _ = self.c.flush();
    }

    fn bouton(&self, numero: u8, appuye: bool) {
        let genre = if appuye { x11rb::protocol::xproto::BUTTON_PRESS_EVENT } else { x11rb::protocol::xproto::BUTTON_RELEASE_EVENT };
        let _ = self.c.xtest_fake_input(genre, numero, 0, x11rb::NONE, 0, 0, 0);
        let _ = self.c.flush();
    }

    fn cacher_pointeur(&mut self, oui: bool) {
        if oui && !self.cache {
            let _ = self.c.xfixes_hide_cursor(self.racine);
            self.cache = true;
        } else if !oui && self.cache {
            let _ = self.c.xfixes_show_cursor(self.racine);
            self.cache = false;
        }
        let _ = self.c.flush();
    }

    /// Les claviers que X connaît : (numéro, nom, maître ?), le clavier
    /// virtuel « Virtual core XTEST keyboard » compris.
    fn claviers(&self) -> Vec<(u8, String, bool)> {
        let Ok(Ok(r)) = self.c.xinput_list_input_devices().map(|c| c.reply()) else { return Vec::new() };
        r.devices.iter().zip(r.names.iter()).filter_map(|(d, n)| {
            let usage = u8::from(d.device_use);
            // 1 : le clavier maître (IsXKeyboard), 3 : un clavier qui lui est rattaché.
            (usage == 1 || usage == 3).then(|| (d.device_id, String::from_utf8_lossy(&n.name).into_owned(), usage == 1))
        }).collect()
    }
}

/// Le curseur orange (grenos-mcp-curseur).
#[derive(Default)]
struct Curseur {
    proc: Option<Child>,
    x: Option<(f64, f64)>,
    refus: bool,
}

impl Curseur {
    fn lancer(&mut self) -> bool {
        if let Some(p) = &mut self.proc {
            if p.try_wait().ok().flatten().is_none() {
                return true;
            }
        }
        if self.refus || std::env::var("GRENOS_MCP_CURSEUR").as_deref() == Ok("0") {
            return false;
        }
        let programme = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("grenos-mcp-curseur")))
            .unwrap_or_else(|| "/usr/lib/grenos/grenos-mcp-curseur".into());
        let mut p = match Command::new(programme).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
            Ok(p) => p,
            Err(e) => {
                journal(&format!("curseur de Claude impossible : {e}"));
                self.refus = true;
                return false;
            }
        };
        // « pret » en 4 s au plus.
        let sortie = p.stdout.take();
        let (envoi, reception) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut l = String::new();
            if let Some(s) = sortie {
                let _ = BufReader::new(s).read_line(&mut l);
            }
            let _ = envoi.send(l);
        });
        if !reception.recv_timeout(Duration::from_secs(4)).is_ok_and(|l| l.starts_with("pret")) {
            journal("le curseur de Claude ne s'est pas affiche");
            let _ = p.kill();
            self.refus = true;
            return false;
        }
        self.proc = Some(p);
        true
    }

    fn envoyer(&mut self, ordre: Value) -> bool {
        if !self.lancer() {
            return false;
        }
        let ok = self.proc.as_mut().and_then(|p| p.stdin.as_mut()).is_some_and(|e| writeln!(e, "{ordre}").and_then(|_| e.flush()).is_ok());
        if !ok {
            self.proc = None;
        }
        ok
    }
}

fn pointeur_reel(e: &mut Etat) -> (i32, i32) {
    if let Some(p) = x_natif(e).ok().and_then(|x| x.pointeur()) {
        return p;
    }
    let lu = Command::new("xdotool").args(["getmouselocation", "--shell"]).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let v = |c: &str| lu.lines().find_map(|l| l.strip_prefix(&format!("{c}="))).and_then(|v| v.parse().ok()).unwrap_or(0);
    (v("X"), v("Y"))
}

fn x_natif(e: &mut Etat) -> Result<&mut X, String> {
    if e.x.is_none() {
        e.x = Some(X::ouvrir()?);
    }
    e.x.as_mut().ok_or_else(|| "pas d'écran X".into())
}

/// Le curseur orange glisse jusqu'en (x, y), coordonnées de la racine.
fn curseur_aller(e: &mut Etat, x: f64, y: f64, duree: Option<f64>, attendre: bool) {
    let (fx, fy) = match e.curseur.x {
        Some(p) => p,
        None => {
            let p = pointeur_reel(e); // première fois : il sort de la souris de la personne
            (p.0 as f64, p.1 as f64)
        }
    };
    let duree = duree.unwrap_or_else(|| (0.15 + ((x - fx).powi(2) + (y - fy).powi(2)).sqrt() / 2800.0).clamp(0.2, 0.7));
    let montre = e.curseur.envoyer(json!({"cmd": "aller", "x": x, "y": y, "duree": duree, "fx": fx, "fy": fy}));
    e.curseur.x = Some((x, y));
    if montre && attendre && duree > 0.0 {
        std::thread::sleep(Duration::from_secs_f64(duree + 0.03));
    }
}

/// Pose le pointeur de la personne en (x, y) SANS qu'elle le voie, fait le
/// geste, puis le lui rend là où il était.
fn avec_le_vrai_pointeur(e: &mut Etat, x: f64, y: f64, geste: &mut dyn FnMut(&X)) -> Result<(), String> {
    let xn = x_natif(e)?;
    let ici = xn.pointeur().unwrap_or((x as i32, y as i32));
    xn.cacher_pointeur(true);
    xn.aller(x, y);
    std::thread::sleep(Duration::from_millis(30));
    geste(xn);
    std::thread::sleep(Duration::from_millis(50));
    xn.aller(ici.0 as f64, ici.1 as f64);
    xn.cacher_pointeur(false);
    Ok(())
}

fn vers_racine(e: &Etat, x: f64, y: f64) -> (f64, f64) {
    let s = if e.repere.echelle == 0.0 { 1.0 } else { e.repere.echelle };
    ((e.repere.x as f64 + x / s).round(), (e.repere.y as f64 + y / s).round())
}

fn vers_capture(e: &Etat, x: f64, y: f64) -> (i64, i64) {
    let s = if e.repere.echelle == 0.0 { 1.0 } else { e.repere.echelle };
    (((x - e.repere.x as f64) * s).round() as i64, ((y - e.repere.y as f64) * s).round() as i64)
}

/// L'arrêt d'urgence : pointeur dans le coin en haut à gauche.
fn verifier_arret(e: &mut Etat) -> Result<(), String> {
    let p = pointeur_reel(e);
    arreter_si(e, Some(p))
}

/// Pareil pour une commande, qui n'a pas besoin d'écran : un pointeur illisible
/// (pas de session graphique) n'est pas un pointeur dans le coin.
fn verifier_arret_commande(e: &mut Etat) -> Result<(), String> {
    let p = x_natif(e).ok().and_then(|x| x.pointeur());
    arreter_si(e, p)
}

fn arreter_si(e: &mut Etat, pointeur: Option<(i32, i32)>) -> Result<(), String> {
    let message = "ARRÊT D'URGENCE : la personne a posé le pointeur dans le coin en haut à gauche. Plus aucune action (souris, clavier, commande, application) jusqu'à ce que Claude soit relancé.";
    if e.arret {
        return Err(message.into());
    }
    if pointeur.is_some_and(|(px, py)| px <= 2 && py <= 2) {
        e.arret = true;
        let _ = Command::new("notify-send").args(["--app-name=grenOS", "Claude arrêté", "Plus aucune action. Relance Claude pour lui rendre la main."]).status();
        return Err(message.into());
    }
    Ok(())
}

// ---- L'écran ------------------------------------------------------------------

fn ecrans() -> Result<Vec<Value>, String> {
    let d = gdk::Display::default().ok_or("pas d'écran X (DISPLAY absent)")?;
    Ok((0..d.n_monitors()).filter_map(|i| d.monitor(i).map(|m| (i, m))).map(|(i, m)| {
        let g = m.geometry();
        json!({"numero": i, "x": g.x(), "y": g.y(), "largeur": g.width(), "hauteur": g.height(), "principal": m.is_primary(), "modele": m.model().map(|s| s.to_string()).unwrap_or_default()})
    }).collect())
}

fn capture(e: &mut Etat, numero: Option<i64>) -> Result<(Vec<u8>, i32, i32), String> {
    let racine = gdk::Window::default_root_window();
    let (x, y, l, h) = match numero {
        None => (0, 0, racine.width(), racine.height()),
        Some(n) => {
            let liste = ecrans()?;
            let m = liste.get(n as usize).ok_or_else(|| format!("écran {n} inconnu (il y en a {})", liste.len()))?;
            let v = |c: &str| m[c].as_i64().unwrap_or(0) as i32;
            (v("x"), v("y"), v("largeur"), v("hauteur"))
        }
    };
    let mut image = racine.pixbuf(x, y, l, h).ok_or("la capture n'a pas pu être lue")?;
    let mut echelle = 1.0;
    if l > LARGEUR_MAX {
        echelle = LARGEUR_MAX as f64 / l as f64;
        image = image.scale_simple(LARGEUR_MAX, ((h as f64 * echelle) as i32).max(1), InterpType::Bilinear).ok_or("réduction impossible")?;
    }
    let png = image.save_to_bufferv("png", &[]).map_err(|_| "la capture n'a pas pu être encodée".to_string())?;
    e.repere = Repere { x, y, echelle };
    Ok((png, image.width(), image.height()))
}

// ---- Le clavier de Claude, à la disposition de la personne ------------------

const VIRTUEL: &str = "XTEST keyboard";

/// Une carte posée, X la relit avec d'autres mots, pour le même clavier :
/// « pc+fr+inet(evdev) » devient « pc_fr_inet(evdev) », et
/// « map[Shift]= Level1; » disparaît. On les compare donc sans ces mots.
fn sans_les_mots_de_x(carte: &[u8]) -> Vec<u8> {
    let mut sortie = Vec::new();
    for ligne in carte.split_inclusive(|&o| o == b'\n') {
        let nue = String::from_utf8_lossy(ligne);
        let nue = nue.trim();
        if nue.starts_with("map[") && nue.ends_with("= Level1;") {
            continue;
        }
        if nue.starts_with("xkb_") && nue.contains('"') {
            sortie.extend(ligne.iter().map(|&o| if o == b'+' { b'_' } else { o }));
        } else {
            sortie.extend_from_slice(ligne);
        }
    }
    sortie
}

fn carte_clavier(numero: u8) -> Option<Vec<u8>> {
    let d = std::env::var("DISPLAY").ok()?;
    let o = Command::new("xkbcomp").args(["-w", "0", "-xkb", "-i", &numero.to_string(), &d, "-"]).stderr(Stdio::null()).output().ok()?;
    (o.status.success() && !o.stdout.trim_ascii().is_empty()).then(|| sans_les_mots_de_x(&o.stdout))
}

fn poser_carte(numero: u8, carte: &[u8]) -> Result<(), String> {
    let d = std::env::var("DISPLAY").map_err(|_| "DISPLAY absent")?;
    let mut p = Command::new("xkbcomp").args(["-w", "0", "-i", &numero.to_string(), "-", &d]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    if let Some(mut entree) = p.stdin.take() {
        let _ = entree.write_all(carte);
    }
    let o = p.wait_with_output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).trim().to_string());
    }
    Ok(())
}

fn nom_disposition(carte: &[u8]) -> String {
    let t = String::from_utf8_lossy(carte);
    t.split("xkb_symbols \"").nth(1).and_then(|r| r.split('"').next()).map(|n| n.replace('_', "+")).unwrap_or_else(|| "?".into())
}

/// Le clavier virtuel prend la carte du vrai clavier. N'échoue jamais : au
/// pire, on tape comme avant.
fn aligner_clavier(e: &mut Etat) {
    let essai = (|| -> Result<(), String> {
        if absente("DISPLAY") {
            return Ok(());
        }
        // GRENOS_MCP_ESSAI_CLAVIERS : la liste en JSON, pour l'essai sans
        // serveur X (linux/tools/essai-mcp-clavier.py).
        let claviers = match std::env::var("GRENOS_MCP_ESSAI_CLAVIERS") {
            Ok(j) => serde_json::from_str::<Vec<(u8, String, bool)>>(&j).map_err(|e| e.to_string())?,
            Err(_) => x_natif(e)?.claviers(),
        };
        let maitre = claviers.iter().find(|c| c.2).map(|c| c.0);
        let virtuel = claviers.iter().find(|c| !c.2 && c.1.ends_with(VIRTUEL)).map(|c| c.0);
        let vrais: Vec<Vec<u8>> = claviers.iter().filter(|c| !c.2 && !c.1.ends_with(VIRTUEL)).filter_map(|c| carte_clavier(c.0)).collect();
        let (Some(virtuel), false) = (virtuel, vrais.is_empty()) else { return Ok(()) };
        let avant = carte_clavier(virtuel);
        let du_maitre = maitre.and_then(carte_clavier);
        // Le dernier vrai clavier utilisé ; sinon la carte la plus portée.
        let voulue = match &du_maitre {
            Some(m) if vrais.contains(m) => m.clone(),
            _ => vrais.iter().max_by_key(|c| vrais.iter().filter(|d| d == c).count()).cloned().unwrap_or_default(),
        };
        let Some(avant) = avant else { return Ok(()) };
        if avant == voulue || e.pose.get(&virtuel) == Some(&(voulue.clone(), Some(avant.clone()))) {
            return Ok(());
        }
        poser_carte(virtuel, &voulue)?;
        e.pose.insert(virtuel, (voulue.clone(), carte_clavier(virtuel)));
        if du_maitre.as_ref() == Some(&avant) {
            if let Some(m) = maitre {
                poser_carte(m, &voulue)?;
            }
        }
        journal(&format!("clavier virtuel : {}, comme le vrai clavier (il était en {})", nom_disposition(&voulue), nom_disposition(&avant)));
        Ok(())
    })();
    if let Err(s) = essai {
        journal(&format!("clavier virtuel laissé tel quel : {s}"));
    }
}

/// « ctrl+shift+t », « super », « Entrée »… vers les noms de xdotool.
fn touches_xdotool(touches: &str) -> Vec<String> {
    let noms: HashMap<&str, &str> = [
        ("ctrl", "ctrl"), ("control", "ctrl"), ("alt", "alt"), ("shift", "shift"), ("maj", "shift"),
        ("super", "super"), ("win", "super"), ("windows", "super"), ("meta", "super"),
        ("enter", "Return"), ("entrée", "Return"), ("entree", "Return"), ("return", "Return"),
        ("esc", "Escape"), ("échap", "Escape"), ("echap", "Escape"), ("escape", "Escape"),
        ("tab", "Tab"), ("space", "space"), ("espace", "space"), ("backspace", "BackSpace"),
        ("retour", "BackSpace"), ("delete", "Delete"), ("suppr", "Delete"), ("up", "Up"),
        ("haut", "Up"), ("down", "Down"), ("bas", "Down"), ("left", "Left"), ("gauche", "Left"),
        ("right", "Right"), ("droite", "Right"), ("home", "Home"), ("end", "End"),
        ("pageup", "Prior"), ("pagedown", "Next"),
    ].into_iter().collect();
    touches.split_whitespace().map(|combinaison| {
        combinaison.replace('-', "+").split('+').filter(|m| !m.is_empty())
            .map(|m| noms.get(m.to_lowercase().as_str()).map(|s| s.to_string()).unwrap_or_else(|| m.to_string()))
            .collect::<Vec<_>>().join("+")
    }).collect()
}

fn xdotool(arguments: &[String]) -> Result<String, String> {
    let o = Command::new("xdotool").args(arguments).output().map_err(|_| "xdotool est absent de cette machine".to_string())?;
    if !o.status.success() {
        let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
        return Err(if e.is_empty() { "xdotool a échoué".into() } else { e });
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

// ---- Les outils ---------------------------------------------------------------

fn texte(t: &str, erreur: bool) -> Value {
    json!({"content": [{"type": "text", "text": t}], "isError": erreur})
}

fn nombre(a: &Value, c: &str) -> Result<f64, String> {
    a[c].as_f64().or_else(|| a[c].as_str().and_then(|s| s.parse().ok())).ok_or_else(|| format!("« {c} » manque"))
}

fn outil(e: &mut Etat, nom: &str, a: &Value) -> Result<Value, String> {
    match nom {
        "executer" => {
            verifier_arret_commande(e)?;
            let commande = a["commande"].as_str().unwrap_or("");
            if commande.trim().is_empty() {
                return Err("commande vide".into());
            }
            let dossier = a["dossier"].as_str().filter(|d| !d.is_empty()).map(|d| d.replacen('~', &natif::maison().to_string_lossy(), 1))
                .unwrap_or_else(|| natif::maison().to_string_lossy().into_owned());
            let delai = a["delai"].as_u64().unwrap_or(DELAI_DEFAUT).clamp(1, 600);
            let mut p = Command::new("bash").args(["-lc", commande]).current_dir(&dossier).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0).spawn().map_err(|e| e.to_string())?;
            let (so, se) = (p.stdout.take(), p.stderr.take());
            let lire = |s: Option<std::process::ChildStdout>| std::thread::spawn(move || { let mut t = Vec::new(); if let Some(mut s) = s { use std::io::Read; let _ = s.read_to_end(&mut t); } t });
            let fo = lire(so);
            let fe = std::thread::spawn(move || { let mut t = Vec::new(); if let Some(mut s) = se { use std::io::Read; let _ = s.read_to_end(&mut t); } t });
            let debut = Instant::now();
            let statut = loop {
                if let Some(s) = p.try_wait().map_err(|e| e.to_string())? {
                    break s;
                }
                if debut.elapsed() > Duration::from_secs(delai) {
                    // SAFETY: tuer le groupe de la commande lancée ici.
                    unsafe { libc::kill(-(p.id() as i32), libc::SIGKILL) };
                    let _ = p.wait();
                    return Ok(texte(&format!("La commande a dépassé {delai} s et a été arrêtée."), true));
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            let (out, err) = (fo.join().unwrap_or_default(), fe.join().unwrap_or_default());
            let mut rendu = String::from_utf8_lossy(&out).into_owned();
            if !err.is_empty() {
                rendu.push_str("\n[erreurs]\n");
                rendu.push_str(&String::from_utf8_lossy(&err));
            }
            if rendu.chars().count() > SORTIE_MAX {
                rendu = rendu.chars().take(SORTIE_MAX).collect::<String>() + &format!("\n[… coupé à {SORTIE_MAX} caractères]");
            }
            let code = statut.code().unwrap_or(-1);
            Ok(texte(&format!("code de retour : {code}\n{}", if rendu.is_empty() { "(rien)" } else { &rendu }), code != 0))
        }
        "capture_ecran" => {
            if e.curseur.proc.is_some() {
                e.curseur.envoyer(json!({"cmd": "signe"}));
            }
            let (png, l, h) = capture(e, a["ecran"].as_i64())?;
            let mut note = format!("Capture {l}x{h} px. TOUTES les coordonnées des outils souris sont dans le repère de cette capture.");
            if let Some((cx, cy)) = e.curseur.x {
                let (x, y) = vers_capture(e, cx, cy);
                note.push_str(&format!(" Le curseur orange « Claude » (le tien) est en ({x}, {y}) ; l'autre est celui de la personne."));
            }
            Ok(json!({"content": [{"type": "image", "data": outils::cles_acces::b64_standard(&png), "mimeType": "image/png"}, {"type": "text", "text": note}]}))
        }
        "lister_ecrans" => Ok(texte(&serde_json::to_string_pretty(&ecrans()?).unwrap_or_default(), false)),
        "souris_deplacer" => {
            verifier_arret(e)?;
            let (x, y) = vers_racine(e, nombre(a, "x")?, nombre(a, "y")?);
            curseur_aller(e, x, y, None, true);
            if a["survol"].as_bool() == Some(true) {
                x_natif(e)?.aller(x, y);
                return Ok(texte(&format!("Curseur de Claude ET pointeur de la personne en ({}, {}).", a["x"], a["y"]), false));
            }
            Ok(texte(&format!("Curseur de Claude en ({}, {}) ; le pointeur de la personne n'a pas bougé.", a["x"], a["y"]), false))
        }
        "souris_cliquer" => {
            verifier_arret(e)?;
            let (x, y) = vers_racine(e, nombre(a, "x")?, nombre(a, "y")?);
            let bouton = match a["bouton"].as_str().unwrap_or("left").to_lowercase().as_str() {
                "right" | "droit" => 3,
                "middle" | "milieu" => 2,
                _ => 1,
            };
            let fois = if a["double"].as_bool() == Some(true) { 2 } else { 1 };
            curseur_aller(e, x, y, None, true);
            avec_le_vrai_pointeur(e, x, y, &mut |xn| {
                for _ in 0..fois {
                    xn.bouton(bouton, true);
                    std::thread::sleep(Duration::from_millis(20));
                    xn.bouton(bouton, false);
                    std::thread::sleep(Duration::from_millis(60));
                }
            })?;
            e.curseur.envoyer(json!({"cmd": "clic"}));
            Ok(texte(&format!("Clic {} en ({}, {}).", if fois == 2 { "double" } else { "simple" }, a["x"], a["y"]), false))
        }
        "souris_glisser" => {
            verifier_arret(e)?;
            let (x1, y1) = vers_racine(e, nombre(a, "x1")?, nombre(a, "y1")?);
            let (x2, y2) = vers_racine(e, nombre(a, "x2")?, nombre(a, "y2")?);
            curseur_aller(e, x1, y1, None, true);
            let (pas, duree_pas) = (30, 0.018);
            curseur_aller(e, x2, y2, Some(pas as f64 * duree_pas), false);
            avec_le_vrai_pointeur(e, x1, y1, &mut |xn| {
                xn.bouton(1, true);
                std::thread::sleep(Duration::from_millis(50));
                // GTK ne commence un glisser qu'après quelques pixels, bouton tenu.
                for i in 1..=pas {
                    let f = i as f64 / pas as f64;
                    let k = if f < 0.5 { 4.0 * f.powi(3) } else { 1.0 - (-2.0 * f + 2.0).powi(3) / 2.0 };
                    xn.aller(x1 + (x2 - x1) * k, y1 + (y2 - y1) * k);
                    std::thread::sleep(Duration::from_secs_f64(duree_pas));
                }
                std::thread::sleep(Duration::from_millis(120));
                xn.bouton(1, false);
            })?;
            Ok(texte(&format!("Glissé de ({}, {}) à ({}, {}).", a["x1"], a["y1"], a["x2"], a["y2"]), false))
        }
        "souris_defiler" => {
            verifier_arret(e)?;
            let (x, y) = vers_racine(e, nombre(a, "x")?, nombre(a, "y")?);
            let bouton = match a["direction"].as_str().unwrap_or("bas").to_lowercase().as_str() {
                "haut" | "up" => 4,
                "gauche" | "left" => 6,
                "droite" | "right" => 7,
                _ => 5,
            };
            let fois = a["quantite"].as_u64().unwrap_or(3).clamp(1, 30);
            curseur_aller(e, x, y, None, true);
            avec_le_vrai_pointeur(e, x, y, &mut |xn| {
                for _ in 0..fois {
                    xn.bouton(bouton, true);
                    xn.bouton(bouton, false);
                    std::thread::sleep(Duration::from_millis(15));
                }
            })?;
            Ok(texte("Défilé.", false))
        }
        "clavier_taper" => {
            verifier_arret(e)?;
            aligner_clavier(e);
            xdotool(&["type".into(), "--delay".into(), "8".into(), "--".into(), a["texte"].as_str().unwrap_or("").into()])?;
            Ok(texte("Texte tapé.", false))
        }
        "clavier_touches" => {
            verifier_arret(e)?;
            aligner_clavier(e);
            let mut arguments = vec!["key".to_string(), "--".to_string()];
            arguments.extend(touches_xdotool(a["touches"].as_str().unwrap_or("")));
            xdotool(&arguments)?;
            Ok(texte(&format!("Touches pressées : {}", a["touches"].as_str().unwrap_or("")), false))
        }
        "lister_fenetres" => {
            let ids = xdotool(&["search".into(), "--onlyvisible".into(), "--name".into(), ".".into()]).unwrap_or_default();
            let lignes: Vec<Value> = ids.split_whitespace().filter_map(|xid| {
                let nom = xdotool(&["getwindowname".into(), xid.into()]).ok()?.trim().to_string();
                (!nom.is_empty()).then(|| json!({"id": xid.parse::<u64>().unwrap_or(0), "titre": nom}))
            }).collect();
            Ok(texte(&serde_json::to_string_pretty(&lignes).unwrap_or_default(), false))
        }
        "activer_fenetre" => {
            verifier_arret(e)?;
            let id = a["id"].as_u64().ok_or("« id » manque")?;
            xdotool(&["windowactivate".into(), "--sync".into(), id.to_string()])?;
            Ok(texte(&format!("Fenêtre {id} au premier plan."), false))
        }
        "ouvrir_application" => {
            verifier_arret_commande(e)?;
            let nom = a["nom"].as_str().unwrap_or("").trim().to_string();
            if nom.is_empty() {
                return Err("nom vide".into());
            }
            // `gtk-launch` lit le .desktop ; à défaut, le programme lui-même.
            for commande in [vec!["gtk-launch".to_string(), nom.clone()], vec![nom.clone()]] {
                if outils::commun::lancer_sans_attendre(Command::new(&commande[0]).args(&commande[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0)) {
                    return Ok(texte(&format!("Lancé : {}", commande.join(" ")), false));
                }
            }
            Err(format!("{nom} ne se lance pas"))
        }
        "attendre" => {
            let s = a["secondes"].as_f64().unwrap_or(1.0).clamp(0.0, 30.0);
            std::thread::sleep(Duration::from_secs_f64(s));
            Ok(texte(&format!("Attendu {s:.1} s."), false))
        }
        _ => Err(format!("outil inconnu : {nom}")),
    }
}

fn schema(proprietes: Value, requis: &[&str]) -> Value {
    json!({"type": "object", "properties": proprietes, "required": requis})
}

fn outils_annonces() -> Value {
    let n = json!({"type": "number"});
    json!([
        {"name": "executer", "description": "Lance une commande bash sur cette machine grenOS (avec les droits de la personne, jamais root) et rend sa sortie. grenOS a aussi « gren » (ses commandes : gren aide) et « grenget » (installer une application du catalogue).",
         "inputSchema": schema(json!({"commande": {"type": "string"}, "dossier": {"type": "string", "description": "dossier de travail, ~ par défaut"}, "delai": {"type": "integer", "description": "secondes, 120 par défaut, 600 au plus"}}), &["commande"])},
        {"name": "capture_ecran", "description": "Prend une capture de l'écran (tous les écrans, ou celui dont on donne le numéro). Les coordonnées des outils souris suivants sont dans le repère de la DERNIÈRE capture.",
         "inputSchema": schema(json!({"ecran": {"type": "integer", "description": "numéro d'écran (voir lister_ecrans) ; absent : tous"}}), &[])},
        {"name": "lister_ecrans", "description": "Liste les écrans branchés : numéro, position, taille, principal.", "inputSchema": schema(json!({}), &[])},
        {"name": "souris_deplacer", "description": "Déplace TON curseur (l'orange « Claude ») en (x, y), repère de la dernière capture ; le pointeur de la personne ne bouge pas. survol=true y pose aussi le vrai pointeur et l'y laisse (menu ou infobulle qui s'ouvre au survol).",
         "inputSchema": schema(json!({"x": n, "y": n, "survol": {"type": "boolean"}}), &["x", "y"])},
        {"name": "souris_cliquer", "description": "Clique en (x, y), repère de la dernière capture. bouton : left, right ou middle. Ton curseur orange va au point ; le pointeur de la personne est rendu à sa place après le clic.",
         "inputSchema": schema(json!({"x": n, "y": n, "bouton": {"type": "string", "enum": ["left", "right", "middle"]}, "double": {"type": "boolean"}}), &["x", "y"])},
        {"name": "souris_glisser", "description": "Appuie en (x1, y1), glisse jusqu'à (x2, y2), relâche.",
         "inputSchema": schema(json!({"x1": n, "y1": n, "x2": n, "y2": n}), &["x1", "y1", "x2", "y2"])},
        {"name": "souris_defiler", "description": "Fait défiler sous (x, y). direction : haut, bas, gauche, droite.",
         "inputSchema": schema(json!({"x": n, "y": n, "direction": {"type": "string", "enum": ["haut", "bas", "gauche", "droite"]}, "quantite": {"type": "integer"}}), &["x", "y"])},
        {"name": "clavier_taper", "description": "Tape un texte, comme au clavier, dans la fenêtre qui a le focus : accents et symboles compris, quelle que soit la disposition du clavier (AZERTY…). Le presse-papiers n'est pas touché.",
         "inputSchema": schema(json!({"texte": {"type": "string"}}), &["texte"])},
        {"name": "clavier_touches", "description": "Presse des touches : « ctrl+c », « super », « alt+tab », « Return ». Plusieurs, séparées par des espaces.",
         "inputSchema": schema(json!({"touches": {"type": "string"}}), &["touches"])},
        {"name": "lister_fenetres", "description": "Liste les fenêtres visibles : identifiant et titre.", "inputSchema": schema(json!({}), &[])},
        {"name": "activer_fenetre", "description": "Met une fenêtre au premier plan, par son identifiant (voir lister_fenetres).", "inputSchema": schema(json!({"id": {"type": "integer"}}), &["id"])},
        {"name": "ouvrir_application", "description": "Ouvre une application par son nom de lanceur (firefox-esr, grenos-parametres, grenplace…) ou de programme.",
         "inputSchema": schema(json!({"nom": {"type": "string"}}), &["nom"])},
        {"name": "attendre", "description": "Attend quelques secondes (30 au plus), le temps qu'une fenêtre s'ouvre.", "inputSchema": schema(json!({"secondes": n}), &[])},
    ])
}

fn repondre(id: &Value, resultat: Option<Value>, erreur: Option<Value>) {
    let mut m = json!({"jsonrpc": "2.0", "id": id});
    match erreur {
        Some(e) => m["error"] = e,
        None => m["result"] = resultat.unwrap_or(json!({})),
    }
    let mut s = std::io::stdout().lock();
    let _ = writeln!(s, "{m}");
    let _ = s.flush();
}

fn traiter(e: &Mutex<Etat>, m: &Value) {
    let Some(id) = m.get("id").filter(|i| !i.is_null()) else { return }; // une notification
    let p = &m["params"];
    match m["method"].as_str() {
        Some("initialize") => repondre(id, Some(json!({
            "protocolVersion": p["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "grenos", "version": VERSION},
            "instructions": "grenOS (Debian) piloté sur la machine de la personne. Prendre une capture avant d'agir à la souris ; les coordonnées suivent la dernière capture.",
        })), None),
        Some("ping") => repondre(id, Some(json!({})), None),
        Some("tools/list") => repondre(id, Some(json!({"tools": outils_annonces()})), None),
        Some("tools/call") => {
            let nom = p["name"].as_str().unwrap_or("");
            if !outils_annonces().as_array().is_some_and(|l| l.iter().any(|o| o["name"] == nom)) {
                return repondre(id, None, Some(json!({"code": -32602, "message": format!("outil inconnu : {nom}")})));
            }
            let mut etat = e.lock().unwrap_or_else(|x| x.into_inner());
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| outil(&mut etat, nom, &p["arguments"])));
            match r {
                Ok(Ok(v)) => repondre(id, Some(v), None),
                Ok(Err(s)) => {
                    journal(&format!("{nom} : {s}"));
                    repondre(id, Some(texte(&format!("{nom} : {s}"), true)), None);
                }
                Err(_) => repondre(id, Some(texte(&format!("{nom} : erreur imprévue"), true)), None),
            }
        }
        Some(autre) => repondre(id, None, Some(json!({"code": -32601, "message": format!("méthode inconnue : {autre}")}))),
        None => repondre(id, None, Some(json!({"code": -32601, "message": "méthode inconnue"}))),
    }
}

fn main() {
    retrouver_session();
    let _ = gtk::init();
    let etat = Mutex::new(Etat { repere: Repere { x: 0, y: 0, echelle: 1.0 }, arret: false, x: None, curseur: Curseur::default(), pose: HashMap::new() });
    journal(&format!("pret ({} outils)", outils_annonces().as_array().map(|l| l.len()).unwrap_or(0)));
    for ligne in std::io::stdin().lock().lines() {
        let Ok(ligne) = ligne else { break };
        let ligne = ligne.trim();
        if ligne.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(ligne) {
            Ok(Value::Array(l)) => l.iter().for_each(|m| traiter(&etat, m)),
            Ok(m) => traiter(&etat, &m),
            Err(_) => repondre(&Value::Null, None, Some(json!({"code": -32700, "message": "JSON illisible"}))),
        }
    }
}

use std::os::unix::process::CommandExt;

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn l_arret_vaut_aussi_pour_les_commandes() {
        let mut e = Etat { repere: Repere { x: 0, y: 0, echelle: 1.0 }, arret: false, x: None, curseur: Curseur::default(), pose: HashMap::new() };
        assert!(arreter_si(&mut e, None).is_ok(), "pas d'écran : ce n'est pas un pointeur dans le coin");
        assert!(arreter_si(&mut e, Some((500, 1))).is_ok());
        e.arret = true;
        assert!(arreter_si(&mut e, None).is_err() && arreter_si(&mut e, Some((500, 500))).is_err(), "arrêté, il le reste");
        assert!(outil(&mut e, "executer", &json!({"commande": "true"})).is_err());
        assert!(outil(&mut e, "ouvrir_application", &json!({"nom": "true"})).is_err());
    }

    #[test]
    fn les_touches() {
        assert_eq!(touches_xdotool("ctrl+shift+t super Entrée alt-tab"), ["ctrl+shift+t", "super", "Return", "alt+Tab"]);
    }

    #[test]
    fn les_cartes_comparees_sans_les_mots_de_x() {
        let a = b"xkb_symbols \"pc+fr+inet(evdev)\" {\n  map[Shift]= Level1;\n  key <AE01> {};\n";
        let b = b"xkb_symbols \"pc_fr_inet(evdev)\" {\n  key <AE01> {};\n";
        assert_eq!(sans_les_mots_de_x(a), sans_les_mots_de_x(b));
        assert_eq!(nom_disposition(&sans_les_mots_de_x(a)), "pc+fr+inet(evdev)");
    }
}
