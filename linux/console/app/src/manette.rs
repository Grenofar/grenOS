//! Le bouton Xbox, même quand un jeu a l'écran.
//!
//! La page lit la manette par l'API Gamepad, mais seulement quand la fenêtre
//! de la Console a le focus. Pendant un jeu, ou sur le bureau, c'est ici
//! qu'on l'entend : on lit les manettes dans /dev/input (systemd les donne au
//! compte de la session : règle « uaccess » des manettes), et un appui sur le
//! bouton Xbox (BTN_MODE) fait revenir la Console.
//!
//! Et si la page ne voit aucune manette par l'API Gamepad (WebKitGTK sans
//! libmanette), les autres boutons passent aussi par ici : « console-geste ».
//!
//! Dans une application ouverte par la Console, la manette devient une
//! souris : tout part vers pointeur.rs.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

use crate::applis::MODE_SOURIS;
use crate::pointeur::{envoyer, Ordre, CLAVIER, STICKS};

/// La manette est-elle à la Console seule en ce moment ? Un jeu, ou Steam en
/// arrière-plan, la liraient sinon en même temps qu'elle : naviguer dans le
/// volet ferait bouger le jeu, et le rond irait deux fois trop vite.
static TENUE: AtomicBool = AtomicBool::new(false);
/// Une autre session a l'écran (la connexion, après une veille) : ce qu'on y
/// tape à la manette n'est pas pour nous.
static AILLEURS: AtomicBool = AtomicBool::new(false);
/// L'écran de connexion : une seule fenêtre, sans gestionnaire, toujours la nôtre.
pub static CONNEXION: AtomicBool = AtomicBool::new(false);
static PRISES: Mutex<Vec<(i32, bool)>> = Mutex::new(Vec::new());
static ENFONCES: Mutex<Vec<u16>> = Mutex::new(Vec::new());

/// EVIOCGRAB : _IOW('E', 0x90, int).
const EVIOCGRAB: libc::c_ulong = 0x4004_4590;

/// Garder la manette pour la Console, ou la rendre. On ne la rend qu'une fois
/// tous les boutons relâchés : le jeu ne reçoit pas un appui à moitié.
pub fn tenir(oui: bool) {
    let oui = oui && !AILLEURS.load(Ordering::SeqCst);
    if !oui && !ENFONCES.lock().unwrap().is_empty() && !AILLEURS.load(Ordering::SeqCst) { return; }
    TENUE.store(oui, Ordering::SeqCst);
    for (fd, tenue) in PRISES.lock().unwrap().iter_mut().filter(|p| p.1 != oui) {
        // SAFETY : le fichier est ouvert tant qu'il est dans la liste (lire_manette).
        let r = unsafe { libc::ioctl(*fd, EVIOCGRAB, oui as libc::c_int) };
        // Déjà prise par un autre : on réessaiera au tour suivant.
        if r == 0 || !oui { *tenue = oui; }
    }
}

/// La session de la Console est-elle à l'écran ? (son terminal virtuel)
fn guetter_session(app: tauri::AppHandle) {
    let Ok(mien) = std::env::var("XDG_VTNR") else { return };
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(400));
        let Ok(actif) = fs::read_to_string("/sys/class/tty/tty0/active") else { continue };
        let ailleurs = actif.trim() != format!("tty{mien}");
        if AILLEURS.swap(ailleurs, Ordering::SeqCst) != ailleurs {
            if ailleurs { tenir(false); }
            let _ = app.emit("console-endormie", ailleurs);
        }
    });
}

const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const BTN_MODE: u16 = 0x13c;

/// Une manette : le périphérique annonce BTN_MODE ou BTN_SOUTH.
fn est_manette(evenement: &str) -> bool {
    let bits = fs::read_to_string(format!("/sys/class/input/{evenement}/device/capabilities/key")).unwrap_or_default();
    // Le masque est écrit en mots hexadécimaux, le plus fort d'abord.
    let mots: Vec<u64> = bits.split_whitespace().rev().filter_map(|m| u64::from_str_radix(m, 16).ok()).collect();
    let a = |bit: usize| mots.get(bit / 64).map(|m| m >> (bit % 64) & 1 == 1).unwrap_or(false);
    a(BTN_MODE as usize) || a(0x130)
}

fn geste_bouton(code: u16) -> Option<&'static str> {
    Some(match code {
        0x130 => "a",
        0x131 => "b",
        0x133 => "x",
        0x134 => "y",
        0x136 => "lb",
        0x137 => "rb",
        0x13a => "vue",
        0x13b => "menu",
        BTN_MODE => "guide",
        _ => return None,
    })
}

/// La croix, partagée avec le fil qui répète une direction tenue.
static CROIX: Mutex<(i32, i32)> = Mutex::new((0, 0));

fn lire_manette(app: tauri::AppHandle, chemin: String, ouvertes: Arc<Mutex<HashSet<String>>>) {
    std::thread::spawn(move || {
        let Ok(mut f) = File::open(&chemin) else {
            ouvertes.lock().unwrap().remove(&chemin);
            return;
        };
        crate::systeme::dire(&format!("manette lue : {chemin}"));
        let fd = f.as_raw_fd();
        PRISES.lock().unwrap().push((fd, false));
        if TENUE.load(Ordering::SeqCst) { tenir(true); }
        let mut enfonces: Vec<u16> = vec![];
        // struct input_event (64 bits) : timeval (16 octets), type u16, code u16, value i32.
        let mut tampon = [0u8; 24];
        while f.read_exact(&mut tampon).is_ok() {
            let genre = u16::from_ne_bytes([tampon[16], tampon[17]]);
            let code = u16::from_ne_bytes([tampon[18], tampon[19]]);
            let valeur = i32::from_ne_bytes([tampon[20], tampon[21], tampon[22], tampon[23]]);
            if genre == EV_KEY && valeur <= 1 {
                let mut e = ENFONCES.lock().unwrap();
                if valeur == 1 { e.push(code); enfonces.push(code); }
                else {
                    enfonces.retain(|c| *c != code);
                    if let Some(i) = e.iter().position(|c| *c == code) { e.remove(i); }
                }
            }
            if AILLEURS.load(Ordering::SeqCst) { continue; }
            if genre == EV_ABS {
                match code {
                    0..=5 => STICKS.lock().unwrap()[code as usize] = valeur,
                    0x10 => CROIX.lock().unwrap().0 = valeur,
                    0x11 => CROIX.lock().unwrap().1 = valeur,
                    _ => {}
                }
                continue;
            }
            if genre != EV_KEY || valeur > 1 { continue; }
            let appuye = valeur == 1;
            let en_souris = MODE_SOURIS.load(Ordering::SeqCst);
            let focus = console_au_premier_plan(&app);
            let direct = TENUE.load(Ordering::SeqCst);
            if code == BTN_MODE && (en_souris || !focus) {
                if !appuye { continue; }
                // Steam double parfois la manette d'une manette virtuelle : un
                // appui, un seul retour.
                {
                    static DERNIER: Mutex<Option<Instant>> = Mutex::new(None);
                    let mut d = DERNIER.lock().unwrap();
                    if d.is_some_and(|d| d.elapsed() < Duration::from_millis(400)) { continue; }
                    *d = Some(Instant::now());
                }
                revenir(&app);
            } else if en_souris {
                // Une application a l'écran : la manette est une souris, et
                // un clavier quand le petit clavier est ouvert.
                if CLAVIER.load(Ordering::SeqCst) {
                    if appuye { if let Some(g) = geste_bouton(code) { let _ = app.emit_to("clavier", "clavier-geste", g); } }
                } else {
                    envoyer(Ordre::Bouton(code, appuye));
                }
            } else if focus && appuye {
                if let Some(g) = geste_bouton(code) { let _ = app.emit(if direct { "console-geste-direct" } else { "console-geste" }, g); }
            }
        }
        // Débranchée : rien ne doit rester enfoncé.
        PRISES.lock().unwrap().retain(|(x, _)| *x != fd);
        ENFONCES.lock().unwrap().retain(|c| !enfonces.contains(c));
        *STICKS.lock().unwrap() = [0; 6];
        *CROIX.lock().unwrap() = (0, 0);
        envoyer(Ordre::Bouton(0x130, false));
        ouvertes.lock().unwrap().remove(&chemin);
    });
}

/// Le bouton Xbox, depuis un jeu, le bureau ou une application. Un jeu tourne :
/// le petit volet, par-dessus lui, sans lui prendre le focus. Sinon, ou si
/// c'est une application qui a l'écran, la Console entière.
fn revenir(app: &tauri::AppHandle) {
    let en_souris = MODE_SOURIS.load(Ordering::SeqCst);
    let bureau = crate::suivi::BUREAU.load(Ordering::SeqCst);
    // Déjà en grand (elle a seulement perdu le focus) : elle le reste.
    let volet = !en_souris && !bureau && crate::forme() == crate::CACHEE && crate::suivi::jeu_a_l_ecran();
    crate::applis::retenir_fenetre_du_jeu();
    let _ = app.emit("console-revenue", volet);
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || if volet { crate::montrer_volet(&app2) } else { crate::montrer(&app2) });
}

fn console_au_premier_plan(app: &tauri::AppHandle) -> bool {
    if CONNEXION.load(Ordering::SeqCst) || crate::forme() == crate::VOLET { return true; }
    // Un chargement est devant tout, même si une fenêtre de passage a le focus.
    if crate::forme() == crate::PLEINE && crate::suivi::en_attente() { return true; }
    crate::forme() == crate::PLEINE && app.get_webview_window("console").and_then(|w| w.is_focused().ok()).unwrap_or(false)
}

/// La direction tenue : la croix, et le stick gauche (sauf quand il est la souris).
fn direction(stick: bool) -> Option<&'static str> {
    let (cx, cy) = *CROIX.lock().unwrap();
    let s = *STICKS.lock().unwrap();
    let (x, y) = if stick { (s[0], s[1]) } else { (0, 0) };
    const SEUIL: i32 = 17000;
    if cy < 0 || (y < -SEUIL && y.abs() >= x.abs()) { Some("haut") }
    else if cy > 0 || (y > SEUIL && y.abs() >= x.abs()) { Some("bas") }
    else if cx < 0 || x < -SEUIL { Some("gauche") }
    else if cx > 0 || x > SEUIL { Some("droite") }
    else { None }
}

/// Une direction tenue se répète, comme une touche : après 0,38 s, puis
/// toutes les 0,11 s. Pour le petit clavier, les flèches d'une application,
/// et la Console quand WebKit ne voit pas la manette.
fn repeter(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut tenue: Option<(&'static str, Instant)> = None;
        loop {
            std::thread::sleep(Duration::from_millis(20));
            let en_souris = MODE_SOURIS.load(Ordering::SeqCst);
            let clavier = en_souris && CLAVIER.load(Ordering::SeqCst);
            let d = if AILLEURS.load(Ordering::SeqCst) { None } else { direction(clavier || !en_souris) };
            let Some(d) = d else { tenue = None; continue };
            let attente = match tenue {
                Some((t, quand)) if t == d => if Instant::now() < quand { continue } else { 110 },
                _ => 380,
            };
            tenue = Some((d, Instant::now() + Duration::from_millis(attente)));
            if clavier { let _ = app.emit_to("clavier", "clavier-geste", d); }
            else if en_souris { envoyer(Ordre::Croix(d)); }
            else if console_au_premier_plan(&app) { let _ = app.emit(if TENUE.load(Ordering::SeqCst) { "console-geste-direct" } else { "console-geste" }, d); }
        }
    });
}

/// Toutes les cinq secondes, les manettes nouvellement branchées.
pub fn ecouter(app: tauri::AppHandle) {
    let ouvertes = Arc::new(Mutex::new(HashSet::new()));
    repeter(app.clone());
    if !CONNEXION.load(Ordering::SeqCst) { guetter_session(app.clone()); }
    std::thread::spawn(move || loop {
        if let Ok(entrees) = fs::read_dir("/dev/input") {
            for e in entrees.flatten() {
                let nom = e.file_name().to_string_lossy().into_owned();
                if !nom.starts_with("event") || !est_manette(&nom) { continue; }
                let chemin = format!("/dev/input/{nom}");
                if ouvertes.lock().unwrap().insert(chemin.clone()) {
                    lire_manette(app.clone(), chemin, ouvertes.clone());
                }
            }
        }
        std::thread::sleep(Duration::from_secs(5));
    });
}
