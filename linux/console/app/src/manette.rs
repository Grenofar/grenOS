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
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

use crate::applis::MODE_SOURIS;
use crate::pointeur::{envoyer, Ordre, CLAVIER, STICKS};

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
        // struct input_event (64 bits) : timeval (16 octets), type u16, code u16, value i32.
        let mut tampon = [0u8; 24];
        while f.read_exact(&mut tampon).is_ok() {
            let genre = u16::from_ne_bytes([tampon[16], tampon[17]]);
            let code = u16::from_ne_bytes([tampon[18], tampon[19]]);
            let valeur = i32::from_ne_bytes([tampon[20], tampon[21], tampon[22], tampon[23]]);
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
            if code == BTN_MODE && (en_souris || !focus) {
                if !appuye { continue; }
                // La Console était cachée (jeu, bureau, application) : elle
                // revient. La page décide de la forme : le petit volet
                // par-dessus le jeu s'il y en a un, la Console sinon. (Ce
                // n'est PAS un « guide » de plus : la page le recacherait.)
                crate::applis::retenir_fenetre_du_jeu();
                let _ = app.emit("console-revenue", ());
                let app2 = app.clone();
                let _ = app.run_on_main_thread(move || crate::montrer(&app2));
            } else if en_souris {
                // Une application a l'écran : la manette est une souris, et
                // un clavier quand le petit clavier est ouvert.
                if CLAVIER.load(Ordering::SeqCst) {
                    if appuye { if let Some(g) = geste_bouton(code) { let _ = app.emit_to("clavier", "clavier-geste", g); } }
                } else {
                    envoyer(Ordre::Bouton(code, appuye));
                }
            } else if focus && appuye {
                if let Some(g) = geste_bouton(code) { let _ = app.emit("console-geste", g); }
            }
        }
        // Débranchée : rien ne doit rester enfoncé.
        *STICKS.lock().unwrap() = [0; 6];
        *CROIX.lock().unwrap() = (0, 0);
        envoyer(Ordre::Bouton(0x130, false));
        ouvertes.lock().unwrap().remove(&chemin);
    });
}

fn console_au_premier_plan(app: &tauri::AppHandle) -> bool {
    app.get_webview_window("console").and_then(|w| w.is_focused().ok()).unwrap_or(false)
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
            let d = direction(clavier || !en_souris);
            let Some(d) = d else { tenue = None; continue };
            let attente = match tenue {
                Some((t, quand)) if t == d => if Instant::now() < quand { continue } else { 110 },
                _ => 380,
            };
            tenue = Some((d, Instant::now() + Duration::from_millis(attente)));
            if clavier { let _ = app.emit_to("clavier", "clavier-geste", d); }
            else if en_souris { envoyer(Ordre::Croix(d)); }
            else if console_au_premier_plan(&app) { let _ = app.emit("console-geste", d); }
        }
    });
}

/// Toutes les cinq secondes, les manettes nouvellement branchées.
pub fn ecouter(app: tauri::AppHandle) {
    let ouvertes = Arc::new(Mutex::new(HashSet::new()));
    repeter(app.clone());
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
