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
//!
//! Un geste, un pas : le stick a deux seuils (il entre à 55 %, il sort à 34 %),
//! une direction tenue garde son axe, et la croix roulée sur sa diagonale n'en
//! envoie pas une deuxième. Avec un seul seuil, un stick qui tremblait avançait
//! de trois tuiles d'un coup (vu au banc d'essai, le 22 décembre).

use std::collections::HashSet;
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::Emitter;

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
/// Notre fenêtre a-t-elle le focus ? Tenu à jour par ses événements (main.rs) :
/// le demander à GTK à chaque appui attendrait son fil, et la manette avec.
pub static FOCUS: AtomicBool = AtomicBool::new(false);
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

/// Une manette, pour la page : `id` s'écrit « 045e-0b12-Nom », comme dans l'API
/// Gamepad (reveil.js le lit).
#[derive(Serialize, Clone)]
pub struct Vue { id: String }

/// Les manettes qu'on lit : la page s'en remet à nous s'il y en a une. Réservées
/// à la Console, elles sont invisibles pour l'API Gamepad de WebKit.
#[tauri::command]
pub fn console_manettes() -> Vec<Vue> {
    PADS.lock().unwrap().iter().filter(|p| !p.virtuelle).map(|p| Vue { id: p.nom.clone() }).collect()
}

/// EVIOCSFF : _IOW('E', 0x80, struct ff_effect), 48 octets.
const EVIOCSFF: libc::c_ulong = 0x4030_4580;

/// Faire vibrer (FF_RUMBLE). Une manette qui ne sait pas, ou ouverte en lecture
/// seule, ne fait rien.
#[tauri::command]
pub fn console_vibrer(duree: u16, force: f64) {
    let force = (force.clamp(0.0, 1.0) * 65535.0) as u16;
    for p in PADS.lock().unwrap().iter_mut().filter(|p| !p.virtuelle) {
        // struct ff_effect : genre, numéro, direction, déclencheur (2), durée,
        // attente, puis à l'octet 16 les deux moteurs.
        let mut e = [0u8; 48];
        e[0..2].copy_from_slice(&0x50u16.to_ne_bytes());
        e[2..4].copy_from_slice(&p.vibration.to_ne_bytes());
        e[10..12].copy_from_slice(&duree.min(1000).to_ne_bytes());
        e[16..18].copy_from_slice(&force.to_ne_bytes());
        e[18..20].copy_from_slice(&force.to_ne_bytes());
        // SAFETY : 48 octets, la taille annoncée ; le fichier est ouvert tant que
        // la manette est dans la liste.
        unsafe {
            if libc::ioctl(p.fd, EVIOCSFF, e.as_mut_ptr()) < 0 { continue; }
            p.vibration = i16::from_ne_bytes([e[2], e[3]]);
            let mut o = [0u8; 24];
            o[16..18].copy_from_slice(&0x15u16.to_ne_bytes());
            o[18..20].copy_from_slice(&(p.vibration as u16).to_ne_bytes());
            o[20..24].copy_from_slice(&1i32.to_ne_bytes());
            libc::write(p.fd, o.as_ptr() as *const _, o.len());
        }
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
            if ailleurs {
                // Ce qui était tenu ne l'est plus pour nous.
                for p in PADS.lock().unwrap().iter_mut() { p.lacher(); }
                *STICKS.lock().unwrap() = [0; 6];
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
/// En Bluetooth, certains micrologiciels Xbox envoient le bouton Xbox sous ce
/// nom (KEY_HOMEPAGE).
const KEY_HOMEPAGE: u16 = 172;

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

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sens { Haut, Bas, Gauche, Droite }

impl Sens {
    fn nom(self) -> &'static str {
        match self { Sens::Haut => "haut", Sens::Bas => "bas", Sens::Gauche => "gauche", Sens::Droite => "droite" }
    }
    /// Combien (x, y) va dans ce sens, et de combien il s'en écarte.
    fn part(self, x: i32, y: i32) -> (i32, i32) {
        match self { Sens::Haut => (-y, x.abs()), Sens::Bas => (y, x.abs()), Sens::Gauche => (-x, y.abs()), Sens::Droite => (x, y.abs()) }
    }
}

/// Le stick entre dans une direction à 55 % de sa course, et n'en sort qu'à 34 %.
const ENTREE: i32 = 18000;
const SORTIE: i32 = 11000;

/// Où va le stick. Une direction tenue le reste tant qu'il n'est pas revenu vers
/// le centre, ou franchement parti sur l'autre axe.
fn sens_du_stick(avant: Option<Sens>, x: i32, y: i32) -> Option<Sens> {
    if let Some(s) = avant {
        let (dedans, a_cote) = s.part(x, y);
        if dedans > SORTIE && !(a_cote > ENTREE && a_cote as i64 * 10 > dedans as i64 * 14) { return avant; }
    }
    if x.abs().max(y.abs()) < ENTREE { return None; }
    Some(if x.abs() > y.abs() { if x > 0 { Sens::Droite } else { Sens::Gauche } } else if y > 0 { Sens::Bas } else { Sens::Haut })
}

/// Où va la croix. Sur sa diagonale, la première direction l'emporte.
fn sens_de_la_croix(avant: Option<Sens>, x: i32, y: i32) -> Option<Sens> {
    if avant.is_some_and(|s| s.part(x, y).0 > 0) { return avant; }
    if y != 0 { Some(if y > 0 { Sens::Bas } else { Sens::Haut }) }
    else if x != 0 { Some(if x > 0 { Sens::Droite } else { Sens::Gauche }) }
    else { None }
}

/// Une manette lue. Chacune a son état : deux manettes, ou une manette et son
/// double, ne s'effacent plus l'une l'autre.
struct Pad {
    fd: i32,
    nom: String,
    /// La manette que Steam invente pour un jeu : la même que la vraie, en retard.
    virtuelle: bool,
    /// Le numéro de l'effet de vibration dans le noyau (-1 : pas encore).
    vibration: i16,
    sticks: [i32; 6],
    croix: (i32, i32),
    sens_stick: Option<Sens>,
    sens_croix: Option<Sens>,
}

impl Pad {
    fn lacher(&mut self) {
        (self.sticks, self.croix, self.sens_stick, self.sens_croix) = ([0; 6], (0, 0), None, None);
    }
    fn suivre(&mut self) {
        self.sens_stick = sens_du_stick(self.sens_stick, self.sticks[0], self.sticks[1]);
        self.sens_croix = sens_de_la_croix(self.sens_croix, self.croix.0, self.croix.1);
    }
}

static PADS: Mutex<Vec<Pad>> = Mutex::new(Vec::new());

/// Le double de Steam ne compte que s'il est seul (Steam Controller : la vraie
/// n'est pas lisible). Son bouton Xbox arrive trop tard : il refermait le volet
/// que le vrai venait d'ouvrir.
fn double_de_steam(fd: i32) -> bool {
    let p = PADS.lock().unwrap();
    p.iter().any(|x| x.fd == fd && x.virtuelle) && p.iter().any(|x| !x.virtuelle)
}

/// Un axe a bougé : l'état de cette manette, puis la souris (le plus poussé des
/// sticks de toutes les manettes).
fn axe(fd: i32, faire: impl FnOnce(&mut Pad)) {
    let mut pads = PADS.lock().unwrap();
    let Some(p) = pads.iter_mut().find(|p| p.fd == fd) else { return };
    faire(p);
    p.suivre();
    let vraie = pads.iter().any(|p| !p.virtuelle);
    let somme = std::array::from_fn(|i| pads.iter().filter(|p| !(vraie && p.virtuelle)).map(|p| p.sticks[i]).max_by_key(|v| v.abs()).unwrap_or(0));
    drop(pads);
    *STICKS.lock().unwrap() = somme;
}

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
        // En écriture aussi, pour la vibration.
        let Ok(mut f) = OpenOptions::new().read(true).write(true).open(&chemin).or_else(|_| File::open(&chemin)) else {
            ouvertes.lock().unwrap().remove(&chemin);
            return;
        };
        let fd = f.as_raw_fd();
        let decrit = |quoi: &str| fs::read_to_string(format!("/sys/class/input/{}/device/{quoi}", chemin.trim_start_matches("/dev/input/"))).unwrap_or_default().trim().to_string();
        let (vendeur, produit, nom) = (decrit("id/vendor"), decrit("id/product"), decrit("name"));
        let virtuelle = vendeur == "28de" && produit == "11ff";
        let nom = if vendeur.is_empty() { nom } else { format!("{vendeur}-{produit}-{nom}") };
        PADS.lock().unwrap().push(Pad { fd, nom, virtuelle, vibration: -1, sticks: [0; 6], croix: (0, 0), sens_stick: None, sens_croix: None });
        PRISES.lock().unwrap().push((fd, false));
        accorder();
        crate::systeme::dire(&format!("manette lue : {chemin}"));
        let _ = app.emit("console-manettes", console_manettes());
        let bornes = bornes(fd);
        // Les gâchettes : (LT, RT) enfoncée ?
        let mut gachettes = [false; 2];
        // struct input_event (64 bits) : timeval (16 octets), type u16, code u16, value i32.
        let mut tampon = [0u8; 24];
        while f.read_exact(&mut tampon).is_ok() {
            let genre = u16::from_ne_bytes([tampon[16], tampon[17]]);
            let code = match u16::from_ne_bytes([tampon[18], tampon[19]]) { KEY_HOMEPAGE if genre == EV_KEY => BTN_MODE, c => c };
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
            if AILLEURS.load(Ordering::SeqCst) || double_de_steam(fd) { continue; }
            if genre == EV_ABS {
                match code {
                    2 | 5 => {
                        // La gâchette va de zéro à son maximum, sans milieu.
                        let (min, max) = bornes[code as usize];
                        let part = (valeur - min) as i64 * 100 / (max - min) as i64;
                        let g = &mut gachettes[(code == 5) as usize];
                        let avant = *g;
                        if part > 60 { *g = true; } else if part < 40 { *g = false; }
                        if *g && !avant && !MODE_SOURIS.load(Ordering::SeqCst) && !en_double(fd, code) && console_au_premier_plan() {
                            dire_geste(&app, if code == 2 { "lt" } else { "rt" });
                        }
                    }
                    0..=5 => { axe(fd, |p| p.sticks[code as usize] = a_l_echelle(valeur, bornes[code as usize])); diriger(&app); }
                    0x10 => { axe(fd, |p| p.croix.0 = valeur); diriger(&app); }
                    0x11 => { axe(fd, |p| p.croix.1 = valeur); diriger(&app); }
                    _ => {}
                }
                continue;
            }
            if genre != EV_KEY || valeur > 1 { continue; }
            let appuye = valeur == 1;
            if appuye && en_double(fd, code) { continue; }
            let en_souris = MODE_SOURIS.load(Ordering::SeqCst);
            let focus = console_au_premier_plan();
            if code == BTN_MODE {
                if !appuye { continue; }
                // Un appui, un seul effet, où qu'on soit.
                {
                    static DERNIER: Mutex<Option<Instant>> = Mutex::new(None);
                    let mut d = DERNIER.lock().unwrap();
                    if d.is_some_and(|d| d.elapsed() < Duration::from_millis(300)) { continue; }
                    *d = Some(Instant::now());
                }
                crate::systeme::dire(if en_souris { "bouton Xbox : depuis une application" } else if focus { "bouton Xbox : dans la Console" } else { "bouton Xbox : depuis un jeu ou le bureau" });
                if en_souris || !focus { revenir(&app); } else { dire_geste(&app, "guide"); }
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
        PADS.lock().unwrap().retain(|p| p.fd != fd);
        PRISES.lock().unwrap().retain(|(x, _)| *x != fd);
        ENFONCES.lock().unwrap().retain(|(f, _)| *f != fd);
        *X_TENU.lock().unwrap() = None;
        *STICKS.lock().unwrap() = [0; 6];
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

pub fn console_au_premier_plan() -> bool {
    if CONNEXION.load(Ordering::SeqCst) || crate::forme() == crate::VOLET { return true; }
    // Un chargement est devant tout, même si une fenêtre de passage a le focus.
    if crate::forme() == crate::PLEINE && crate::suivi::en_attente() { return true; }
    // Sans bureau, la Console en grand est toujours ce qu'on regarde : une
    // fenêtre qui vole le focus en passant ne rend pas la manette muette.
    if crate::forme() == crate::PLEINE && crate::suivi::en_session() && !crate::suivi::BUREAU.load(Ordering::SeqCst) { return true; }
    crate::forme() == crate::PLEINE && FOCUS.load(Ordering::SeqCst)
}

/// La direction tenue : la croix, sinon le stick gauche (sauf quand il est la souris).
fn direction(stick: bool) -> Option<Sens> {
    let p = PADS.lock().unwrap();
    let vraie = p.iter().any(|x| !x.virtuelle);
    let mut miennes = p.iter().filter(|x| !(vraie && x.virtuelle));
    miennes.clone().find_map(|x| x.sens_croix).or_else(|| if stick { miennes.find_map(|x| x.sens_stick) } else { None })
}

/// Une direction part tout de suite, puis se répète tant qu'elle est tenue : de
/// plus en plus vite, pour traverser une longue rangée.
struct Repetition { tenue: Option<(Sens, Instant, u32)> }

impl Repetition {
    /// Faut-il envoyer un pas maintenant ?
    fn pas(&mut self, sens: Option<Sens>, maintenant: Instant) -> bool {
        let ms = Duration::from_millis;
        let Some(s) = sens else { self.tenue = None; return false };
        match self.tenue {
            None => { self.tenue = Some((s, maintenant + ms(360), 1)); true }
            // On a glissé d'une direction à l'autre sans lâcher : le pouce roule
            // sur la croix. Elle ne compte que si elle dure.
            Some((t, _, _)) if t != s => { self.tenue = Some((s, maintenant + ms(70), 0)); false }
            Some((_, quand, _)) if maintenant < quand => false,
            Some((_, _, n)) => {
                self.tenue = Some((s, maintenant + ms(match n { 0 => 360, 1..=5 => 110, _ => 65 }), n + 1));
                true
            }
        }
    }
}

/// Pour la page, le petit clavier, et les flèches d'une application.
fn diriger(app: &tauri::AppHandle) {
    static REPETITION: Mutex<Repetition> = Mutex::new(Repetition { tenue: None });
    let en_souris = MODE_SOURIS.load(Ordering::SeqCst);
    let clavier = en_souris && CLAVIER.load(Ordering::SeqCst);
    let d = if AILLEURS.load(Ordering::SeqCst) { None } else { direction(clavier || !en_souris) };
    if !REPETITION.lock().unwrap().pas(d, Instant::now()) { return; }
    let Some(d) = d.map(Sens::nom) else { return };
    if clavier { let _ = app.emit_to("clavier", "clavier-geste", d); }
    else if en_souris { envoyer(Ordre::Croix(d)); }
    else if console_au_premier_plan() { dire_geste(app, d); }
}

fn repeter(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(15));
        diriger(&app);
        let mut x = X_TENU.lock().unwrap();
        if x.is_some_and(|q| Instant::now() >= q) {
            *x = Some(Instant::now() + Duration::from_millis(110));
            drop(x);
            if !MODE_SOURIS.load(Ordering::SeqCst) && console_au_premier_plan() { dire_geste(&app, "x"); }
        }
    });
}

/// Attendre que /dev/input change (une manette branchée, ou rallumée), deux
/// secondes au plus. Sans inotify, on repasse simplement plus souvent.
struct Branchements(i32);

impl Branchements {
    fn ouvrir() -> Self {
        // SAFETY : un descripteur à nous, gardé toute la vie du programme.
        Branchements(unsafe {
            let fd = libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK);
            if fd >= 0 { libc::inotify_add_watch(fd, c"/dev/input".as_ptr(), libc::IN_CREATE | libc::IN_ATTRIB | libc::IN_MOVED_TO); }
            fd
        })
    }
    fn attendre(&self) {
        if self.0 < 0 { std::thread::sleep(Duration::from_millis(700)); return; }
        let mut p = libc::pollfd { fd: self.0, events: libc::POLLIN, revents: 0 };
        let mut poubelle = [0u8; 4096];
        // SAFETY : un seul descripteur, et un tampon à nous.
        unsafe { if libc::poll(&mut p, 1, 2000) > 0 { while libc::read(self.0, poubelle.as_mut_ptr() as *mut _, poubelle.len()) > 0 {} } }
    }
}

/// Les manettes, dès qu'elles arrivent : on rallume souvent la sienne avec le
/// bouton Xbox, et l'appui suivant doit déjà marcher (il fallait jusqu'à cinq
/// secondes avant la 0.8).
pub fn ecouter(app: tauri::AppHandle) {
    let ouvertes = Arc::new(Mutex::new(HashSet::new()));
    repeter(app.clone());
    if !CONNEXION.load(Ordering::SeqCst) { guetter_session(app.clone()); }
    std::thread::spawn(move || {
        let branchements = Branchements::ouvrir();
        loop {
            for e in fs::read_dir("/dev/input").into_iter().flatten().flatten() {
                let nom = e.file_name().to_string_lossy().into_owned();
                let chemin = format!("/dev/input/{nom}");
                if !nom.starts_with("event") || ouvertes.lock().unwrap().contains(&chemin) || !est_manette(&nom) { continue; }
                ouvertes.lock().unwrap().insert(chemin.clone());
                lire_manette(app.clone(), chemin, ouvertes.clone());
            }
            branchements.attendre();
        }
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
    fn un_stick_qui_tremble_reste_un_seul_geste() {
        let mut s = None;
        let mut entrees = 0;
        for x in [18500, 16500, 18200, 16800, 18900, 16000, 12000] {
            let n = sens_du_stick(s, x, 0);
            if n != s { entrees += 1; }
            s = n;
        }
        assert_eq!((s, entrees), (Some(Sens::Droite), 1));
        assert_eq!(sens_du_stick(s, 9000, 0), None);
        // Un peu de travers : on garde la direction ; franchement ailleurs : on change.
        assert_eq!(sens_du_stick(Some(Sens::Droite), 24000, 23000), Some(Sens::Droite));
        assert_eq!(sens_du_stick(Some(Sens::Droite), 12000, 28000), Some(Sens::Bas));
        assert_eq!(sens_du_stick(None, 0, -30000), Some(Sens::Haut));
        assert_eq!(sens_du_stick(None, 15000, 15000), None);
    }

    #[test]
    fn la_croix_sur_sa_diagonale() {
        // Droite, puis le bas s'y ajoute, puis la droite est relâchée la première.
        let mut s = None;
        let t = Instant::now();
        let mut r = Repetition { tenue: None };
        let mut pas = vec![];
        for (ms, x, y) in [(0, 1, 0), (30, 1, 1), (60, 0, 1), (80, 0, 0)] {
            s = sens_de_la_croix(s, x, y);
            if r.pas(s, t + Duration::from_millis(ms)) { pas.push(s.unwrap()); }
        }
        assert_eq!(pas, [Sens::Droite]);
    }

    #[test]
    fn une_direction_tenue_accelere() {
        let t = Instant::now();
        let mut r = Repetition { tenue: None };
        let quand: Vec<u64> = (0..3000).filter(|ms| r.pas(Some(Sens::Bas), t + Duration::from_millis(*ms))).collect();
        assert_eq!(&quand[..3], [0, 360, 470]);
        assert_eq!(quand.last().unwrap() - quand[quand.len() - 2], 65);
        // Relâchée puis reprise : tout de suite.
        assert!(!r.pas(None, t));
        assert!(r.pas(Some(Sens::Bas), t));
        // Changée sans relâcher : si elle dure.
        assert!(!r.pas(Some(Sens::Droite), t));
        assert!(!r.pas(Some(Sens::Droite), t + Duration::from_millis(50)));
        assert!(r.pas(Some(Sens::Droite), t + Duration::from_millis(80)));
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
