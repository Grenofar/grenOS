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

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{Emitter, Manager};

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

fn lire_manette(app: tauri::AppHandle, chemin: String, ouvertes: Arc<Mutex<HashSet<String>>>) {
    std::thread::spawn(move || {
        let Ok(mut f) = File::open(&chemin) else {
            ouvertes.lock().unwrap().remove(&chemin);
            return;
        };
        crate::systeme::dire(&format!("manette lue : {chemin}"));
        // struct input_event (64 bits) : timeval (16 octets), type u16, code u16, value i32.
        let mut tampon = [0u8; 24];
        let mut croix = (0i32, 0i32);
        let sticks = Arc::new(Mutex::new([0i32; 6]));
        souris(app.clone(), sticks.clone(), chemin.clone(), ouvertes.clone());
        while f.read_exact(&mut tampon).is_ok() {
            let genre = u16::from_ne_bytes([tampon[16], tampon[17]]);
            let code = u16::from_ne_bytes([tampon[18], tampon[19]]);
            let valeur = i32::from_ne_bytes([tampon[20], tampon[21], tampon[22], tampon[23]]);
            if genre == EV_ABS && (code as usize) < 6 { sticks.lock().unwrap()[code as usize] = valeur; }
            // Le navigateur au premier plan : la manette est une souris.
            if crate::navigateur::actif(&app) {
                if genre == EV_KEY && valeur == 1 { bouton_navigateur(&app, code); }
                continue;
            }
            let focus = app.get_webview_window("console").and_then(|w| w.is_focused().ok()).unwrap_or(false);
            if genre == EV_KEY && valeur == 1 {
                if code == BTN_MODE && !focus {
                    // La Console était cachée (jeu, bureau) : elle revient. La
                    // page décide de la forme : le petit volet par-dessus le
                    // jeu s'il y en a un, l'accueil sinon. (Ce n'est PAS un
                    // « guide » de plus : la page le recacherait aussitôt.)
                    let _ = app.emit("console-revenue", ());
                    let app2 = app.clone();
                    let _ = app.run_on_main_thread(move || crate::montrer(&app2));
                } else if focus {
                    if let Some(g) = geste_bouton(code) { let _ = app.emit("console-geste", g); }
                }
            } else if genre == EV_ABS && focus && (code == 0x10 || code == 0x11) {
                // La croix (ABS_HAT0X / ABS_HAT0Y) : -1, 0, 1.
                let avant = croix;
                if code == 0x10 { croix.0 = valeur } else { croix.1 = valeur }
                let g = match (code, valeur) {
                    (0x10, -1) if avant.0 != -1 => Some("gauche"),
                    (0x10, 1) if avant.0 != 1 => Some("droite"),
                    (0x11, -1) if avant.1 != -1 => Some("haut"),
                    (0x11, 1) if avant.1 != 1 => Some("bas"),
                    _ => None,
                };
                if let Some(g) = g { let _ = app.emit("console-geste", g); }
            }
        }
        ouvertes.lock().unwrap().remove(&chemin);
    });
}

/// Les boutons quand le navigateur a l'écran.
fn bouton_navigateur(app: &tauri::AppHandle, code: u16) {
    let action = |a: &str| { let _ = crate::navigateur::console_navigateur_action(app.clone(), a.into(), None); };
    match code {
        0x130 => { let _ = std::process::Command::new("xdotool").args(["click", "1"]).status(); }
        0x131 => action("retour"),
        0x133 => action("recharger"),
        // Y : écrire. La Console revient avec son clavier ; le texte validé
        // arrive dans le champ de la page (console_navigateur_action « texte »).
        0x134 => {
            let _ = app.emit("console-navigateur-ecrire", ());
            let app2 = app.clone();
            let _ = app.run_on_main_thread(move || crate::montrer(&app2));
        }
        // Xbox ou ☰ : refermer le navigateur, revenir à la Console.
        BTN_MODE | 0x13b => {
            let _ = app.emit("console-navigateur-ferme", ());
            action("fermer");
        }
        _ => {}
    }
}

/// Le stick gauche bouge la souris, le droit fait défiler — seulement quand
/// le navigateur a l'écran. Trente fois par seconde, par xdotool.
fn souris(app: tauri::AppHandle, sticks: Arc<Mutex<[i32; 6]>>, chemin: String, ouvertes: Arc<Mutex<HashSet<String>>>) {
    std::thread::spawn(move || {
        let mut defile = 0u32;
        loop {
            std::thread::sleep(Duration::from_millis(33));
            if !ouvertes.lock().unwrap().contains(&chemin) { return; }
            if !crate::navigateur::actif(&app) { continue; }
            let s = *sticks.lock().unwrap();
            let norme = |v: i32| { let x = v as f64 / 32768.0; if x.abs() < 0.18 { 0.0 } else { x } };
            let (x, y) = (norme(s[0]), norme(s[1]));
            if x != 0.0 || y != 0.0 {
                // Plus le stick est poussé, plus la souris va vite (courbe au carré).
                let v = |a: f64| (a * a.abs() * 28.0).round() as i32;
                let _ = std::process::Command::new("xdotool").args(["mousemove_relative", "--", &v(x).to_string(), &v(y).to_string()]).status();
            }
            let ry = norme(s[4]);
            defile += 1;
            if ry != 0.0 && defile % (if ry.abs() > 0.7 { 2 } else { 4 }) == 0 {
                let _ = std::process::Command::new("xdotool").args(["click", if ry > 0.0 { "5" } else { "4" }]).status();
            }
        }
    });
}

/// Toutes les cinq secondes, les manettes nouvellement branchées.
pub fn ecouter(app: tauri::AppHandle) {
    let ouvertes = Arc::new(Mutex::new(HashSet::new()));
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
