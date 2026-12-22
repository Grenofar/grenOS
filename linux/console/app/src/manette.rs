//! Le bouton Xbox, même quand un jeu a l'écran.
//!
//! On lit les manettes dans /dev/input (systemd les donne au compte de la
//! session : règle « uaccess » des manettes). Pendant un jeu, ou sur le bureau,
//! un appui sur le bouton Xbox (BTN_MODE) fait revenir la Console.
//!
//! Tous les gestes de la page viennent d'ici aussi (« console-geste »), et de
//! nulle part ailleurs : l'API Gamepad de WebKit perd le fil dès que la manette
//! est réservée (elle croit une direction encore tenue, et le volet ne bougeait
//! plus). La page n'y revient que si aucune manette n'est lisible ici.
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
static ENFONCES: Mutex<Vec<(i32, u16)>> = Mutex::new(Vec::new());

/// EVIOCGRAB : _IOW('E', 0x90, int).
const EVIOCGRAB: libc::c_ulong = 0x4004_4590;
/// EVIOCGKEY(96) : les touches enfoncées, telles que le noyau les voit.
const EVIOCGKEY: libc::c_ulong = 0x8060_4518;
/// EVIOCGABS(0) : les bornes d'un axe (six entiers).
const EVIOCGABS: libc::c_ulong = 0x8018_4540;

/// Un bouton de cette manette est-il enfoncé ? On le demande au noyau : un
/// relâchement manqué laisserait sinon la manette réservée pour toujours.
fn boutons_tenus(fd: i32) -> bool {
    let mut t = [0u8; 96];
    // SAFETY : 96 octets, la taille annoncée par la demande.
    if unsafe { libc::ioctl(fd, EVIOCGKEY, t.as_mut_ptr()) } >= 0 {
        return (0x120..0x140).any(|b: usize| t[b / 8] >> (b % 8) & 1 == 1);
    }
    ENFONCES.lock().unwrap().iter().any(|(f, _)| *f == fd)
}

/// Les bornes de chaque axe : ±32768 (Xbox), 0 à 255 (PlayStation)…
fn bornes(fd: i32) -> [(i32, i32); 6] {
    std::array::from_fn(|axe| {
        let mut a = [0i32; 6];
        // SAFETY : struct input_absinfo, six entiers.
        let r = unsafe { libc::ioctl(fd, EVIOCGABS + axe as libc::c_ulong, a.as_mut_ptr()) };
        if r >= 0 && a[2] > a[1] { (a[1], a[2]) } else { (-32768, 32767) }
    })
}

/// La même échelle pour toutes : -32768 à 32767, zéro au milieu.
fn a_l_echelle(v: i32, (min, max): (i32, i32)) -> i32 {
    (((v - min) as i64 * 65535 / (max - min) as i64) - 32768) as i32
}

/// Garder la manette pour la Console, ou la rendre.
pub fn tenir(oui: bool) {
    TENUE.store(oui && !AILLEURS.load(Ordering::SeqCst), Ordering::SeqCst);
    accorder();
}

/// Réserver ou rendre, manette par manette, et seulement quand ses boutons sont
/// relâchés : ni le jeu ni Steam ne doivent voir un appui à moitié (Steam
/// croirait le bouton Xbox encore tenu). Refait à chaque relâchement.
fn accorder() {
    let oui = TENUE.load(Ordering::SeqCst);
    let partir = AILLEURS.load(Ordering::SeqCst);
    for (fd, tenue) in PRISES.lock().unwrap().iter_mut().filter(|p| p.1 != oui) {
        if !partir && boutons_tenus(*fd) { continue; }
        // SAFETY : le fichier est ouvert tant qu'il est dans la liste (lire_manette).
        let r = unsafe { libc::ioctl(*fd, EVIOCGRAB, oui as libc::c_int) };
        // Déjà prise par un autre : on réessaiera au tour suivant.
        if r == 0 || !oui { *tenue = oui; }
    }
}

/// Combien de manettes on lit : la page s'en remet à nous s'il y en a une.
#[tauri::command]
pub fn console_manettes() -> usize { PRISES.lock().unwrap().len() }

/// La session de la Console est-elle à l'écran ? (son terminal virtuel)
fn guetter_session(app: tauri::AppHandle) {
    let Ok(mien) = std::env::var("XDG_VTNR") else { return };
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(400));
        let Ok(actif) = fs::read_to_string("/sys/class/tty/tty0/active") else { continue };
        let ailleurs = actif.trim() != format!("tty{mien}");
        if AILLEURS.swap(ailleurs, Ordering::SeqCst) != ailleurs {
            if ailleurs {
                // Ce qui était tenu ne l'est plus pour nous.
                *STICKS.lock().unwrap() = [0; 6];
                *CROIX.lock().unwrap() = (0, 0);
                *X_TENU.lock().unwrap() = None;
                envoyer(Ordre::Bouton(0x130, false));
                tenir(false);
            }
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
        0x13d => "l3",
        0x13e => "r3",
        BTN_MODE => "guide",
        _ => return None,
    })
}

/// La croix, partagée avec le fil qui répète une direction tenue.
static CROIX: Mutex<(i32, i32)> = Mutex::new((0, 0));
/// X tenu se répète aussi : il efface, au clavier.
static X_TENU: Mutex<Option<Instant>> = Mutex::new(None);

/// Steam double parfois la manette d'une manette virtuelle : le même bouton,
/// venu d'une autre manette au même instant, ne compte qu'une fois.
fn en_double(fd: i32, code: u16) -> bool {
    static DERNIER: Mutex<Option<(i32, u16, Instant)>> = Mutex::new(None);
    let mut d = DERNIER.lock().unwrap();
    if d.is_some_and(|(f, c, t)| f != fd && c == code && t.elapsed() < Duration::from_millis(90)) { return true; }
    *d = Some((fd, code, Instant::now()));
    false
}

fn dire_geste(app: &tauri::AppHandle, g: &str) { let _ = app.emit_to("console", "console-geste", g); }

fn lire_manette(app: tauri::AppHandle, chemin: String, ouvertes: Arc<Mutex<HashSet<String>>>) {
    std::thread::spawn(move || {
        let Ok(mut f) = File::open(&chemin) else {
            ouvertes.lock().unwrap().remove(&chemin);
            return;
        };
        crate::systeme::dire(&format!("manette lue : {chemin}"));
        let fd = f.as_raw_fd();
        PRISES.lock().unwrap().push((fd, false));
        accorder();
        let _ = app.emit("console-manettes", console_manettes());
        let bornes = bornes(fd);
        // Les gâchettes : (LT, RT) enfoncée ?
        let mut gachettes = [false; 2];
        // struct input_event (64 bits) : timeval (16 octets), type u16, code u16, value i32.
        let mut tampon = [0u8; 24];
        while f.read_exact(&mut tampon).is_ok() {
            let genre = u16::from_ne_bytes([tampon[16], tampon[17]]);
            let code = u16::from_ne_bytes([tampon[18], tampon[19]]);
            let valeur = i32::from_ne_bytes([tampon[20], tampon[21], tampon[22], tampon[23]]);
            if genre == EV_KEY && valeur <= 1 {
                let mut e = ENFONCES.lock().unwrap();
                e.retain(|p| *p != (fd, code));
                if valeur == 1 { e.push((fd, code)); }
                drop(e);
                if valeur == 0 {
                    if code == 0x133 { *X_TENU.lock().unwrap() = None; }
                    accorder();
                }
            }
            if AILLEURS.load(Ordering::SeqCst) { continue; }
            if genre == EV_ABS {
                match code {
                    2 | 5 => {
                        // La gâchette va de zéro à son maximum, sans milieu.
                        let (min, max) = bornes[code as usize];
                        let part = (valeur - min) as i64 * 100 / (max - min) as i64;
                        let g = &mut gachettes[(code == 5) as usize];
                        let avant = *g;
                        if part > 60 { *g = true; } else if part < 40 { *g = false; }
                        if *g && !avant && !MODE_SOURIS.load(Ordering::SeqCst) && !en_double(fd, code) && console_au_premier_plan(&app) {
                            dire_geste(&app, if code == 2 { "lt" } else { "rt" });
                        }
                    }
                    0..=5 => { STICKS.lock().unwrap()[code as usize] = a_l_echelle(valeur, bornes[code as usize]); diriger(&app); }
                    0x10 => { CROIX.lock().unwrap().0 = valeur; diriger(&app); }
                    0x11 => { CROIX.lock().unwrap().1 = valeur; diriger(&app); }
                    _ => {}
                }
                continue;
            }
            if genre != EV_KEY || valeur > 1 { continue; }
            let appuye = valeur == 1;
            if appuye && en_double(fd, code) { continue; }
            let en_souris = MODE_SOURIS.load(Ordering::SeqCst);
            let focus = console_au_premier_plan(&app);
            if code == BTN_MODE && (en_souris || !focus) {
                if !appuye { continue; }
                // Un appui, un seul retour.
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
                if code == 0x133 { *X_TENU.lock().unwrap() = Some(Instant::now() + Duration::from_millis(380)); }
                if let Some(g) = geste_bouton(code) { dire_geste(&app, g); }
            }
        }
        // Débranchée : rien ne doit rester enfoncé.
        PRISES.lock().unwrap().retain(|(x, _)| *x != fd);
        ENFONCES.lock().unwrap().retain(|(f, _)| *f != fd);
        *X_TENU.lock().unwrap() = None;
        *STICKS.lock().unwrap() = [0; 6];
        *CROIX.lock().unwrap() = (0, 0);
        envoyer(Ordre::Bouton(0x130, false));
        let _ = app.emit("console-manettes", console_manettes());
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
    if volet { crate::annoncer_volet(app); return; }
    let _ = app.emit("console-revenue", false);
    crate::montrer_bientot(app);
}

fn console_au_premier_plan(app: &tauri::AppHandle) -> bool {
    if CONNEXION.load(Ordering::SeqCst) || crate::forme() == crate::VOLET { return true; }
    // Un chargement est devant tout, même si une fenêtre de passage a le focus.
    if crate::forme() == crate::PLEINE && crate::suivi::en_attente() { return true; }
    // Sans bureau, la Console en grand est toujours ce qu'on regarde : une
    // fenêtre qui vole le focus en passant ne rend pas la manette muette.
    if crate::forme() == crate::PLEINE && crate::suivi::en_session() && !crate::suivi::BUREAU.load(Ordering::SeqCst) { return true; }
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

/// Une direction part tout de suite, puis se répète tant qu'elle est tenue,
/// comme une touche : après 0,38 s, puis toutes les 0,11 s. Pour la page, le
/// petit clavier, et les flèches d'une application.
fn diriger(app: &tauri::AppHandle) {
    static DIRECTION: Mutex<Option<(&'static str, Instant)>> = Mutex::new(None);
    let en_souris = MODE_SOURIS.load(Ordering::SeqCst);
    let clavier = en_souris && CLAVIER.load(Ordering::SeqCst);
    let d = if AILLEURS.load(Ordering::SeqCst) { None } else { direction(clavier || !en_souris) };
    {
        let mut tenue = DIRECTION.lock().unwrap();
        let Some(d) = d else { *tenue = None; return };
        let attente = match *tenue {
            Some((t, quand)) if t == d => if Instant::now() < quand { return } else { 110 },
            _ => 380,
        };
        *tenue = Some((d, Instant::now() + Duration::from_millis(attente)));
    }
    let Some(d) = d else { return };
    if clavier { let _ = app.emit_to("clavier", "clavier-geste", d); }
    else if en_souris { envoyer(Ordre::Croix(d)); }
    else if console_au_premier_plan(app) { dire_geste(app, d); }
}

fn repeter(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(20));
        diriger(&app);
        let mut x = X_TENU.lock().unwrap();
        if x.is_some_and(|q| Instant::now() >= q) {
            *x = Some(Instant::now() + Duration::from_millis(110));
            drop(x);
            if !MODE_SOURIS.load(Ordering::SeqCst) && console_au_premier_plan(&app) { dire_geste(&app, "x"); }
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

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn tous_les_sticks_a_la_meme_echelle() {
        assert_eq!(a_l_echelle(-32768, (-32768, 32767)), -32768);
        assert_eq!(a_l_echelle(32767, (-32768, 32767)), 32767);
        assert_eq!(a_l_echelle(0, (-32768, 32767)), 0);
        // PlayStation : 0 à 255, 128 au repos.
        assert!(a_l_echelle(128, (0, 255)).abs() < 300);
        assert_eq!(a_l_echelle(255, (0, 255)), 32767);
        assert_eq!(a_l_echelle(0, (0, 255)), -32768);
    }

    #[test]
    fn une_manette_doublee_ne_compte_qu_une_fois() {
        assert!(!en_double(3, 0x130));
        assert!(en_double(4, 0x130));
        // La même manette, deux fois vite : deux vrais appuis.
        assert!(!en_double(3, 0x130));
        assert!(!en_double(4, 0x131));
    }
}
