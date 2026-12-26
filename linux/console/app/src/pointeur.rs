//! La manette comme souris et comme clavier, dans les applications ouvertes
//! depuis la Console (navigateur, Spotify, Discord, Steam…).
//!
//! * Le CURSEUR : un petit rond qui remplace la flèche. Il s'agrandit sur ce
//!   qui se clique, montre des flèches quand on fait défiler, se referme quand
//!   on clique. Dessiné par GTK dans une fenêtre minuscule que la souris
//!   traverse. Une vraie souris bouge ? La flèche habituelle revient.
//! * Le PETIT CLAVIER : un clic dans un champ de texte l'ouvre, en bas de
//!   l'écran, sans prendre le focus — chaque lettre va droit dans le champ.
//!
//! Tout passe par le serveur X (XTest pour bouger, cliquer et taper ; XFixes
//! pour savoir quelle forme a la flèche : une main, une barre de texte…). Un
//! seul fil s'en occupe, et il dort quand la Console n'a rien ouvert.

use crate::applis::MODE_SOURIS;
use crate::systeme::dire;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::{c_int, c_ulong};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use x11_dl::{xcursor, xfixes, xlib, xtest};

/// Les sticks : gauche x, gauche y, LT, droit x, droit y, RT (manette.rs).
pub static STICKS: Mutex<[i32; 6]> = Mutex::new([0; 6]);
/// Le petit clavier est-il affiché ?
pub static CLAVIER: AtomicBool = AtomicBool::new(false);
/// La vitesse de la souris, en pour cent (Réglages → Lisibilité et confort).
static VITESSE: AtomicU32 = AtomicU32::new(100);
/// La taille du rond, en pour cent (même endroit).
static GROSSEUR: AtomicU32 = AtomicU32::new(100);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Forme { Repos, Cliquable, Texte }

#[derive(Clone, Copy)]
struct Vue {
    x: i32,
    y: i32,
    forme: Forme,
    /// Sens du défilement en cours : (droite, bas), et jusqu'à quand le montrer.
    defile: (i32, i32),
    defile_fin: Option<Instant>,
    appuye: bool,
    /// C'est la manette qui tient la souris (et pas une vraie souris).
    manette: bool,
}

static VUE: Mutex<Vue> = Mutex::new(Vue { x: 0, y: 0, forme: Forme::Repos, defile: (0, 0), defile_fin: None, appuye: false, manette: false });

pub enum Ordre {
    /// Un bouton de la manette (code evdev), appuyé ou relâché.
    Bouton(u16, bool),
    Croix(&'static str),
    Texte(String),
    Touche(String),
}

static ENVOI: OnceLock<Mutex<Sender<Ordre>>> = OnceLock::new();

pub fn envoyer(o: Ordre) {
    if let Some(e) = ENVOI.get() {
        let _ = e.lock().unwrap().send(o);
    }
}

// ------------------------------------------------------------ serveur X

struct X {
    x: xlib::Xlib,
    test: xtest::Xf86vmode,
    fixes: xfixes::Xlib,
    curseurs: Option<xcursor::Xcursor>,
    d: *mut xlib::Display,
    racine: c_ulong,
    /// Les flèches du thème qu'on sait nommer : empreinte → forme.
    connues: HashMap<u64, Forme>,
    cachee: bool,
    /// Une touche du clavier sans lettre, prêtée aux caractères absents.
    libre: Option<u8>,
}

fn empreinte(l: usize, h: usize, pixels: impl Iterator<Item = u32>) -> u64 {
    let mut e: u64 = 0xcbf2_9ce4_8422_2325;
    for v in [l as u32, h as u32].into_iter().chain(pixels) {
        e = (e ^ v as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    e
}

/// Une barre de texte se reconnaît à sa silhouette : haute, étroite, pleine
/// au milieu. Pour les applications qui dessinent leurs flèches elles-mêmes.
fn silhouette_texte(l: usize, h: usize, opaque: impl Fn(usize, usize) -> bool) -> bool {
    let (mut g, mut d, mut haut, mut bas) = (l, 0, h, 0);
    for y in 0..h {
        for x in 0..l {
            if opaque(x, y) { g = g.min(x); d = d.max(x); haut = haut.min(y); bas = bas.max(y); }
        }
    }
    if g > d || haut > bas { return false; }
    let (large, grand) = (d - g + 1, bas - haut + 1);
    let milieu = g + large / 2;
    let plein = (haut..=bas).filter(|y| opaque(milieu, *y) || (milieu > 0 && opaque(milieu - 1, *y))).count();
    grand >= 12 && large * 2 <= grand && plein * 10 >= grand * 8
}

fn forme_nommee(nom: &str) -> Option<Forme> {
    match nom {
        "text" | "xterm" | "ibeam" | "vertical-text" => Some(Forme::Texte),
        "pointer" | "hand" | "hand1" | "hand2" | "pointing_hand" => Some(Forme::Cliquable),
        "" => None,
        _ => Some(Forme::Repos),
    }
}

impl X {
    fn ouvrir() -> Option<X> {
        let x = xlib::Xlib::open().ok()?;
        let test = xtest::Xf86vmode::open().ok()?;
        let fixes = xfixes::Xlib::open().ok()?;
        let curseurs = xcursor::Xcursor::open().ok();
        // SAFETY : une connexion à soi, employée par ce seul fil.
        unsafe {
            let d = (x.XOpenDisplay)(std::ptr::null());
            if d.is_null() { return None; }
            let racine = (x.XDefaultRootWindow)(d);
            let mut moi = X { x, test, fixes, curseurs, d, racine, connues: HashMap::new(), cachee: false, libre: None };
            moi.apprendre();
            Some(moi)
        }
    }

    /// Les flèches du thème, aux tailles courantes : on les reconnaîtra même
    /// quand l'application ne dit pas leur nom.
    fn apprendre(&mut self) {
        let Some(c) = &self.curseurs else { return };
        // SAFETY : les images rendues par Xcursor sont lues puis détruites.
        unsafe {
            let theme = (c.XcursorGetTheme)(self.d);
            let taille = (c.XcursorGetDefaultSize)(self.d);
            for (nom, forme) in [("text", Forme::Texte), ("xterm", Forme::Texte), ("ibeam", Forme::Texte),
                                 ("pointer", Forme::Cliquable), ("hand2", Forme::Cliquable), ("hand1", Forme::Cliquable), ("pointing_hand", Forme::Cliquable)] {
                let nom = CString::new(nom).unwrap();
                for t in [taille, 24, 32, 48, 64] {
                    let i = (c.XcursorLibraryLoadImage)(nom.as_ptr(), theme, t);
                    if i.is_null() { continue; }
                    let (l, h) = ((*i).width as usize, (*i).height as usize);
                    let p = std::slice::from_raw_parts((*i).pixels, l * h);
                    self.connues.insert(empreinte(l, h, p.iter().copied()), forme);
                    (c.XcursorImageDestroy)(i);
                }
            }
        }
    }

    fn position(&self) -> (i32, i32) {
        let (mut r, mut e) = (0, 0);
        let (mut x, mut y, mut a, mut b): (c_int, c_int, c_int, c_int) = (0, 0, 0, 0);
        let mut m = 0;
        // SAFETY : simple lecture de la position de la souris.
        unsafe { (self.x.XQueryPointer)(self.d, self.racine, &mut r, &mut e, &mut x, &mut y, &mut a, &mut b, &mut m); }
        (x, y)
    }

    fn forme(&self) -> Forme {
        // SAFETY : l'image rendue par XFixes est lue, puis libérée par XFree.
        unsafe {
            let i = (self.fixes.XFixesGetCursorImage)(self.d);
            if i.is_null() { return Forme::Repos; }
            let nom = if (*i).name.is_null() { String::new() } else { CStr::from_ptr((*i).name).to_string_lossy().into_owned() };
            let forme = forme_nommee(&nom).unwrap_or_else(|| {
                let (l, h) = ((*i).width as usize, (*i).height as usize);
                // Un « unsigned long » par pixel : 32 bits utiles.
                let p = std::slice::from_raw_parts((*i).pixels, l * h);
                if let Some(f) = self.connues.get(&empreinte(l, h, p.iter().map(|v| *v as u32))) { return *f; }
                if silhouette_texte(l, h, |x, y| (p[y * l + x] >> 24) & 0xff > 100) { Forme::Texte } else { Forme::Repos }
            });
            (self.x.XFree)(i as *mut _);
            forme
        }
    }

    fn bouger(&self, dx: i32, dy: i32) {
        // x11-dl déclare un argument d'écran que la vraie fonction n'a pas (elle
        // prend x, y, délai) : avec lui, tout se décalait d'un cran, et le stick
        // poussé à droite faisait DESCENDRE le rond (vu le 22 décembre).
        type Vraie = unsafe extern "C" fn(*mut xlib::Display, c_int, c_int, c_ulong) -> c_int;
        // SAFETY : la signature de X11/extensions/XTest.h ; notre connexion.
        unsafe {
            let f = std::mem::transmute::<*const (), Vraie>(self.test.XTestFakeRelativeMotionEvent as *const ());
            f(self.d, dx, dy, 0);
            (self.x.XFlush)(self.d);
        }
    }

    fn souris(&self, bouton: u32, appuye: bool) {
        // SAFETY : idem.
        unsafe { (self.test.XTestFakeButtonEvent)(self.d, bouton, appuye as c_int, 0); (self.x.XFlush)(self.d); }
    }

    /// Relâche le clic s'il est tenu. Rend `true` s'il l'était.
    fn lacher(&self) -> bool {
        let tenu = std::mem::take(&mut VUE.lock().unwrap().appuye);
        if tenu { self.souris(1, false); }
        tenu
    }

    fn cran(&self, bouton: u32) { self.souris(bouton, true); self.souris(bouton, false); }

    fn cacher(&mut self, oui: bool) {
        if oui == self.cachee { return; }
        self.cachee = oui;
        // SAFETY : si la Console s'arrête, le serveur X rend la flèche tout seul.
        unsafe {
            if oui { (self.fixes.XFixesHideCursor)(self.d, self.racine); } else { (self.fixes.XFixesShowCursor)(self.d, self.racine); }
            (self.x.XFlush)(self.d);
        }
    }

    fn code(&self, symbole: c_ulong) -> u8 {
        // SAFETY : lecture de la table du clavier.
        unsafe { (self.x.XKeysymToKeycode)(self.d, symbole) }
    }

    fn presser(&self, code: u8, appuye: bool) {
        if code == 0 { return; }
        // SAFETY : événement synthétique.
        unsafe { (self.test.XTestFakeKeyEvent)(self.d, code as u32, appuye as c_int, 0); }
    }

    fn accord(&self, avec: &[c_ulong], symbole: c_ulong) {
        for m in avec { self.presser(self.code(*m), true); }
        let c = self.code(symbole);
        self.presser(c, true);
        self.presser(c, false);
        for m in avec.iter().rev() { self.presser(self.code(*m), false); }
        // SAFETY : on attend que le serveur ait tout pris.
        unsafe { (self.x.XSync)(self.d, 0); }
    }

    /// (groupe actif, Verr. Maj enfoncée). Lu dans un tampon à soi : la
    /// structure déclarée par x11-dl n'a pas l'ordre ni la taille de la vraie.
    fn etat_clavier(&self) -> (i32, bool) {
        let mut t = [0u64; 8];
        // SAFETY : 64 octets, la vraie structure en fait moins de 24.
        let o = unsafe {
            (self.x.XkbGetState)(self.d, 0x0100, t.as_mut_ptr() as *mut _);
            std::slice::from_raw_parts(t.as_ptr() as *const u8, 16)
        };
        (o[0] as i32, o[9] & 2 != 0)
    }

    /// Où est ce caractère sur le clavier de la personne : (touche, niveau).
    /// Niveau : 1 avec Maj, 2 avec AltGr, 3 avec les deux.
    fn trouver(&self, c: char, groupe: i32) -> Option<(u8, i32)> {
        let symboles = symboles_de(c);
        let (min, max) = self.bornes();
        (min..=max).flat_map(|code| (0..4).map(move |n| (code as u8, n)))
            // SAFETY : lecture de la table du clavier.
            .find(|(code, n)| symboles.contains(&unsafe { (self.x.XkbKeycodeToKeysym)(self.d, *code, groupe, *n) }))
    }

    fn bornes(&self) -> (c_int, c_int) {
        let (mut min, mut max) = (0, 0);
        // SAFETY : lecture des bornes du clavier.
        unsafe { (self.x.XDisplayKeycodes)(self.d, &mut min, &mut max); }
        (min, max)
    }

    /// Taper un caractère, quelle que soit la disposition (AZERTY, é, œ, «).
    fn taper(&mut self, c: char) {
        let (groupe, verr_maj) = self.etat_clavier();
        let Some((code, niveau)) = self.trouver(c, groupe) else { return self.taper_emprunte(symboles_de(c)[0]) };
        // Verr. Maj inverse les lettres : on le compense.
        let maj = (niveau & 1 == 1) != (verr_maj && c.is_alphabetic());
        let mut avec = vec![];
        if maj { avec.push(SHIFT); }
        if niveau & 2 == 2 { avec.push(ALTGR); }
        for m in &avec { self.presser(self.code(*m), true); }
        self.presser(code, true);
        self.presser(code, false);
        for m in avec.iter().rev() { self.presser(self.code(*m), false); }
        // SAFETY : on attend que le serveur ait tout pris.
        unsafe { (self.x.XSync)(self.d, 0); }
    }

    /// Un caractère que ce clavier n'a pas : on le prête un instant à une
    /// touche vide, comme le fait xdotool.
    fn taper_emprunte(&mut self, symbole: c_ulong) {
        let (min, max) = self.bornes();
        if self.libre.is_none() {
            self.libre = (min..=max).rev().find(|code| (0..4).all(|n| unsafe { (self.x.XkbKeycodeToKeysym)(self.d, *code as u8, 0, n) } == 0)).map(|c| c as u8);
        }
        let Some(code) = self.libre else { return };
        // SAFETY : on ne touche qu'à une touche sans symbole, et on la rend vide.
        unsafe {
            let mut s = [symbole, symbole];
            (self.x.XChangeKeyboardMapping)(self.d, code as c_int, 2, s.as_mut_ptr(), 1);
            (self.x.XSync)(self.d, 0);
            std::thread::sleep(Duration::from_millis(40));
            self.presser(code, true);
            self.presser(code, false);
            (self.x.XSync)(self.d, 0);
            std::thread::sleep(Duration::from_millis(40));
            let mut vide = [0, 0];
            (self.x.XChangeKeyboardMapping)(self.d, code as c_int, 2, vide.as_mut_ptr(), 1);
            (self.x.XSync)(self.d, 0);
        }
    }
}

const SHIFT: c_ulong = 0xffe1;
const CTRL: c_ulong = 0xffe3;
const ALT: c_ulong = 0xffe9;
const ALTGR: c_ulong = 0xfe03;

/// Les « keysym » d'un caractère : l'ancien nom s'il en a un, puis l'Unicode.
fn symboles_de(c: char) -> Vec<c_ulong> {
    let u = c as c_ulong;
    if u < 0x100 { return vec![u]; }
    let ancien = match c { '€' => Some(0x20ac), 'œ' => Some(0x13bd), 'Œ' => Some(0x13bc), 'Ÿ' => Some(0x13be), _ => None };
    ancien.into_iter().chain([0x0100_0000 | u]).collect()
}

fn touche_nommee(nom: &str) -> Option<c_ulong> {
    Some(match nom {
        "haut" => 0xff52, "bas" => 0xff54, "gauche" => 0xff51, "droite" => 0xff53,
        "entree" => 0xff0d, "effacer" => 0xff08, "echap" => 0xff1b,
        _ => return None,
    })
}

// ------------------------------------------------------------ le fil

fn norme(v: i32) -> f64 {
    let x = v as f64 / 32768.0;
    // La zone morte, puis une course qui repart de zéro : pas de saut.
    if x.abs() < 0.16 { 0.0 } else { (x.abs() - 0.16) / 0.84 * x.signum() }
}

/// Le rond, stick à fond et réglage à 100 % : pixels par seconde.
const ELAN_MAX: f64 = 1650.0;
/// Le défilement, stick à fond : crans de molette par seconde.
const CRANS_MAX: f64 = 25.0;

/// Le temps d'un tour, en secondes. Plafonné : après un blocage, pas de saut.
fn duree(d: Duration) -> f64 { d.as_secs_f64().min(0.040) }

/// Le chemin du rond pendant `dt` secondes, en pixels. Doux au centre pour
/// viser, rapide au bout pour traverser l'écran.
fn chemin(jx: f64, jy: f64, vitesse: f64, dt: f64) -> (f64, f64) {
    let elan = jx.hypot(jy).min(1.0).powf(1.3) * ELAN_MAX * vitesse * dt;
    (jx * elan, jy * elan)
}

/// Les crans de molette (et leurs fractions) pendant `dt` secondes.
fn crans(d: f64, dt: f64) -> f64 { d * d.abs() * CRANS_MAX * dt }

pub fn demarrer(app: tauri::AppHandle) {
    let (envoi, reception) = channel();
    let _ = ENVOI.set(Mutex::new(envoi));
    std::thread::spawn(move || {
        let mut x: Option<X> = None;
        let (mut reste_x, mut reste_y, mut cran_x, mut cran_y) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let (mut dernier, mut bouge_le) = ((0, 0), Instant::now());
        let mut tour = 0u32;
        let mut avant = Instant::now();
        let mut texte_vise = false;
        loop {
            let attente = if MODE_SOURIS.load(Ordering::SeqCst) { 12 } else { 250 };
            let ordre = match reception.recv_timeout(Duration::from_millis(attente)) {
                Ok(o) => Some(o),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            // Lu APRÈS l'attente : le mode a pu changer pendant, et le premier
            // clic dans une application serait perdu.
            if !MODE_SOURIS.load(Ordering::SeqCst) {
                if let Some(x) = &mut x {
                    x.lacher();
                    x.cacher(false);
                }
                VUE.lock().unwrap().manette = false;
                avant = Instant::now();
                continue;
            }
            if x.is_none() { x = X::ouvrir(); }
            let Some(x) = &mut x else { dire("pointeur : pas de serveur X"); std::thread::sleep(Duration::from_secs(2)); continue };

            if let Some(o) = ordre {
                match o {
                    // Relâché : toujours, même si la télé est passée devant
                    // entre-temps, et seulement si le clic était bien tenu.
                    // Un clic dans un champ de texte : le petit clavier.
                    Ordre::Bouton(0x130, false) => if x.lacher() && texte_vise { ouvrir_clavier(&app); },
                    Ordre::Bouton(0x130, true) if crate::navigateur::tele(&app) => x.accord(&[], touche_nommee("entree").unwrap()),
                    Ordre::Bouton(0x130, true) => {
                        texte_vise = x.forme() == Forme::Texte;
                        x.souris(1, true);
                        VUE.lock().unwrap().appuye = true;
                    }
                    Ordre::Bouton(0x131, true) => {
                        if !crate::navigateur::page_precedente(&app) { x.accord(&[ALT], touche_nommee("gauche").unwrap()); }
                    }
                    Ordre::Bouton(0x133, true) => x.cran(3),
                    Ordre::Bouton(0x134, true) => ouvrir_clavier(&app),
                    Ordre::Bouton(0x136, true) => x.accord(&[CTRL, SHIFT], 0xff09),
                    Ordre::Bouton(0x137, true) => x.accord(&[CTRL], 0xff09),
                    Ordre::Bouton(0x13b, true) => x.accord(&[], touche_nommee("entree").unwrap()),
                    Ordre::Bouton(..) => {}
                    Ordre::Croix(sens) => if let Some(t) = touche_nommee(sens) { x.accord(&[], t) },
                    Ordre::Texte(t) => for c in t.chars().take(200) { x.taper(c) },
                    Ordre::Touche(t) => if let Some(s) = touche_nommee(&t) { x.accord(&[], s) },
                }
            }

            // Petit clavier ouvert : les boutons vont à lui, le relâchement du
            // clic n'arriverait jamais ici.
            if CLAVIER.load(Ordering::SeqCst) { x.lacher(); }

            let dt = duree(avant.elapsed());
            avant = Instant::now();
            let s = *STICKS.lock().unwrap();
            // Le petit clavier prend le stick gauche ; le droit fait toujours défiler.
            let (jx, jy) = if CLAVIER.load(Ordering::SeqCst) { (0.0, 0.0) } else { (norme(s[0]), norme(s[1])) };
            let (dx, dy) = (norme(s[3]), norme(s[4]));
            let v = VITESSE.load(Ordering::Relaxed) as f64 / 100.0;
            let (ax, ay) = chemin(jx, jy, v, dt);
            reste_x += ax;
            reste_y += ay;
            let (px, py) = (reste_x.trunc(), reste_y.trunc());
            reste_x -= px;
            reste_y -= py;
            let pousse = px != 0.0 || py != 0.0;
            if pousse { x.bouger(px as i32, py as i32); bouge_le = Instant::now(); }

            cran_y = if dy == 0.0 { 0.0 } else { cran_y + crans(dy, dt) };
            cran_x = if dx == 0.0 { 0.0 } else { cran_x + crans(dx, dt) };
            while cran_y.abs() >= 1.0 { x.cran(if cran_y > 0.0 { 5 } else { 4 }); cran_y -= cran_y.signum(); }
            while cran_x.abs() >= 1.0 { x.cran(if cran_x > 0.0 { 7 } else { 6 }); cran_x -= cran_x.signum(); }

            tour = tour.wrapping_add(1);
            let position = x.position();
            let forme = (tour % 6 == 0).then(|| x.forme());
            let mut vue = VUE.lock().unwrap();
            // La souris a bougé sans la manette : une vraie souris. On lui rend sa flèche.
            if position != dernier && bouge_le.elapsed() > Duration::from_millis(250) { vue.manette = false; }
            if pousse || dx != 0.0 || dy != 0.0 || vue.appuye { vue.manette = true; }
            dernier = position;
            (vue.x, vue.y) = position;
            if let Some(f) = forme { vue.forme = f; }
            if dx.abs().max(dy.abs()) > 0.0 {
                vue.defile = if dy.abs() >= dx.abs() { (0, dy.signum() as i32) } else { (dx.signum() as i32, 0) };
                vue.defile_fin = Some(Instant::now() + Duration::from_millis(220));
            }
            let cacher = vue.manette;
            drop(vue);
            x.cacher(cacher);
        }
    });
}

/// Un rectangle aux coins ronds, ligne par ligne.
fn coins_ronds(l: i32, h: i32, r: i32) -> gtk::cairo::Region {
    let region = gtk::cairo::Region::create();
    for y in 0..h {
        let d = (r - y).max(y - (h - 1 - r)).max(0) as f64;
        let retrait = (r as f64 - ((r * r) as f64 - d * d).max(0.0).sqrt()).round() as i32;
        let _ = region.union_rectangle(&gtk::cairo::RectangleInt::new(retrait, y, l - 2 * retrait, 1));
    }
    region
}

// ------------------------------------------------- le rond, à l'écran

/// La fenêtre du rond, fixe : le plus gros réglage y tient, liseré compris.
const TAILLE: i32 = 120;
/// Le plus grand rayon (quand on défile) et la largeur du liseré, avant échelle.
const RAYON_MAX: f64 = 22.0;
const LISERE: f64 = 6.0;

/// Du réglage (en pour cent) au facteur appliqué à tout le dessin.
fn echelle(pour_cent: u32) -> f64 { pour_cent as f64 / 100.0 * 1.15 }

/// Tout ce qui change le dessin : pareil qu'avant, on ne redessine pas.
#[derive(Clone, Copy, PartialEq)]
struct Dessin {
    forme: Forme,
    /// Le sens du défilement à montrer.
    defile: Option<(i32, i32)>,
    appuye: bool,
    /// Le clic qui se referme, de 0 à 1.
    fermeture: f64,
    echelle: f64,
}

thread_local! {
    static DESSIN: std::cell::Cell<Dessin> = const { std::cell::Cell::new(Dessin { forme: Forme::Repos, defile: None, appuye: false, fermeture: 0.0, echelle: 1.15 }) };
}

/// Un pas vers le but, en douceur ; arrivé tout près, on y est.
fn vers(valeur: f64, but: f64) -> f64 {
    let v = valeur + (but - valeur) * 0.35;
    if (but - v).abs() < 0.01 { but } else { v }
}

thread_local! { static ROND: RefCell<Option<gtk::Window>> = const { RefCell::new(None) }; }

/// Prêt à dessiner le rond (appelé une fois, au premier programme ouvert).
pub fn montrer(app: &tauri::AppHandle) {
    let _ = app.run_on_main_thread(|| ROND.with(|r| {
        if r.borrow().is_some() { return; }
        let f = gtk::Window::new(gtk::WindowType::Popup);
        f.set_app_paintable(true);
        f.set_default_size(TAILLE, TAILLE);
        f.set_accept_focus(false);
        if let Some(v) = gtk::prelude::WidgetExt::screen(&f).and_then(|s| s.rgba_visual()) { f.set_visual(Some(&v)); }
        // La souris passe à travers : on clique ce qui est dessous.
        f.input_shape_combine_region(Some(&gtk::cairo::Region::create()));
        f.shape_combine_region(Some(&contour()));
        f.connect_draw(|_, c| { dessiner(c); gtk::glib::Propagation::Stop });
        let fenetre = f.clone();
        let (mut place, mut tour) = (None, 0u32);
        gtk::glib::timeout_add_local(Duration::from_millis(16), move || {
            let v = *VUE.lock().unwrap();
            if !(v.manette && MODE_SOURIS.load(Ordering::SeqCst)) {
                if fenetre.is_visible() { fenetre.hide(); }
                place = None;
                return gtk::glib::ControlFlow::Continue;
            }
            let e = fenetre.scale_factor().max(1);
            let ici = (v.x / e - TAILLE / 2, v.y / e - TAILLE / 2);
            if place != Some(ici) { fenetre.move_(ici.0, ici.1); place = Some(ici); }
            if !fenetre.is_visible() { fenetre.show(); }
            // Un menu qui s'ouvre se met par-dessus : le rond repasse devant.
            tour = tour.wrapping_add(1);
            if tour % 15 == 0 { if let Some(f) = fenetre.window() { f.raise(); } }
            let ancien = DESSIN.with(|d| d.get());
            let nouveau = Dessin {
                forme: v.forme,
                defile: v.defile_fin.filter(|f| *f > Instant::now()).map(|_| v.defile),
                appuye: v.appuye,
                // Le clic se referme et se rouvre en douceur.
                fermeture: vers(ancien.fermeture, if v.appuye { 1.0 } else { 0.0 }),
                echelle: echelle(GROSSEUR.load(Ordering::Relaxed)),
            };
            if nouveau != ancien {
                DESSIN.with(|d| d.set(nouveau));
                fenetre.shape_combine_region(Some(&contour()));
                fenetre.queue_draw();
            }
            gtk::glib::ControlFlow::Continue
        });
        *r.borrow_mut() = Some(f);
    }));
}

/// La fenêtre du rond a la forme exacte du dessin : l'anneau et le point du
/// milieu. Ailleurs, il n'y a pas de fenêtre du tout, donc on voit toujours à
/// travers. La transparence ne suffisait pas : devant une application en plein
/// écran, le compositeur s'arrête, et le tour du rond devenait un carré noir.
fn contour() -> gtk::cairo::Region {
    use gtk::cairo::{Context, Format, ImageSurface, RectangleInt, Region};
    let region = Region::create();
    let Ok(mut s) = ImageSurface::create(Format::ARgb32, TAILLE, TAILLE) else { return region };
    if let Ok(c) = Context::new(&s) { dessiner(&c); }
    let pas = s.stride() as usize;
    let Ok(p) = s.data() else { return region };
    for y in 0..TAILLE as usize {
        let plein = |x: usize| x < TAILLE as usize && p[y * pas + x * 4 + 3] >= 128;
        let mut x = 0;
        while x < TAILLE as usize {
            let debut = x;
            while plein(x) { x += 1; }
            if x > debut { let _ = region.union_rectangle(&RectangleInt::new(debut as i32, y as i32, (x - debut) as i32, 1)); }
            x += 1;
        }
    }
    region
}

fn dessiner(c: &gtk::cairo::Context) {
    use std::f64::consts::PI;
    let v = DESSIN.with(|d| d.get());
    let m = TAILLE as f64 / 2.0;
    c.set_operator(gtk::cairo::Operator::Source);
    c.set_source_rgba(0.0, 0.0, 0.0, 0.0);
    let _ = c.paint();
    c.set_operator(gtk::cairo::Operator::Over);
    // Un seul facteur, autour du centre : rayons, traits, point et flèches.
    c.translate(m, m);
    c.scale(v.echelle, v.echelle);
    c.translate(-m, -m);
    let rayon = (if v.defile.is_some() { RAYON_MAX } else if v.forme == Forme::Cliquable { 19.0 } else { 14.0 }) - v.fermeture * 5.0;
    // Un liseré sombre autour du trait clair : lisible sur du blanc comme sur du
    // noir. Rien dedans : on voit ce qu'on vise. Le trait bleuit sur ce qui se clique.
    c.arc(m, m, rayon, 0.0, 2.0 * PI);
    c.set_source_rgb(0.02, 0.03, 0.06);
    c.set_line_width(LISERE);
    let _ = c.stroke_preserve();
    if v.forme == Forme::Cliquable || v.appuye { c.set_source_rgb(0.49, 0.83, 0.99) } else { c.set_source_rgb(1.0, 1.0, 1.0) }
    c.set_line_width(3.0);
    let _ = c.stroke();
    // Au milieu : une flèche double qui dit le sens, une barre de texte, ou le point visé.
    let traits = |dessin: &dyn Fn()| {
        c.set_line_cap(gtk::cairo::LineCap::Round);
        c.set_line_join(gtk::cairo::LineJoin::Round);
        dessin();
        c.set_source_rgba(0.02, 0.03, 0.06, 0.75);
        c.set_line_width(6.5);
        let _ = c.stroke_preserve();
        c.set_source_rgba(1.0, 1.0, 1.0, 1.0);
        c.set_line_width(3.0);
        let _ = c.stroke();
    };
    if let Some((sx, sy)) = v.defile {
        let (sx, sy) = (sx as f64, sy as f64);
        traits(&|| for d in [-3.0, 4.0] {
            let (bx, by) = (m + sx * d, m + sy * d);
            c.move_to(bx - sx * 4.0 - sy * 7.0, by - sy * 4.0 - sx * 7.0);
            c.line_to(bx + sx * 3.0, by + sy * 3.0);
            c.line_to(bx - sx * 4.0 + sy * 7.0, by - sy * 4.0 + sx * 7.0);
        });
    } else if v.forme == Forme::Texte {
        traits(&|| { c.move_to(m, m - 6.0); c.line_to(m, m + 6.0); });
    } else {
        c.arc(m, m, 4.2, 0.0, 2.0 * PI);
        c.set_source_rgba(0.02, 0.03, 0.06, 0.75);
        let _ = c.fill();
        c.arc(m, m, 2.8, 0.0, 2.0 * PI);
        c.set_source_rgba(1.0, 1.0, 1.0, 1.0);
        let _ = c.fill();
    }
}

// ----------------------------------------------------- le petit clavier

/// Le petit clavier, en bas de l'écran où est la souris (en haut si elle est
/// en bas) : il ne cache pas ce qu'on écrit, et ne prend jamais le focus.
pub fn ouvrir_clavier(app: &tauri::AppHandle) { ouvrir_clavier_a(app, false) }

/// En bas, où que soit la souris : ce qu'on écrit est en haut (discussion Steam).
pub fn ouvrir_clavier_en_bas(app: &tauri::AppHandle) { ouvrir_clavier_a(app, true) }

fn ouvrir_clavier_a(app: &tauri::AppHandle, en_bas: bool) {
    if CLAVIER.swap(true, Ordering::SeqCst) { return; }
    let (x, y) = { let v = VUE.lock().unwrap(); (v.x, v.y) };
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        let ecran = a.available_monitors().ok().into_iter().flatten().find(|m| {
            let (p, t) = (m.position(), m.size());
            x >= p.x && x < p.x + t.width as i32 && y >= p.y && y < p.y + t.height as i32
        }).or_else(|| a.primary_monitor().ok().flatten());
        let (px, py, pl, ph, e) = ecran.map_or((0, 0, 1920, 1080, 1.0), |m| (m.position().x, m.position().y, m.size().width as i32, m.size().height as i32, m.scale_factor()));
        let l = (pl as f64 * 0.5).clamp(640.0, 1100.0).min(pl as f64);
        let h = l * 0.42;
        let f = match a.get_webview_window("clavier") {
            Some(f) => f,
            // Sa taille dès la création : donnée après, la première ouverture
            // l'ignorait, et le clavier débordait en bas de l'écran.
            None => match WebviewWindowBuilder::new(&a, "clavier", WebviewUrl::App("petit-clavier.html".into()))
                .title("grenOS Console — clavier").decorations(false).transparent(true).always_on_top(true).inner_size(l / e, h / e)
                .skip_taskbar(true).focusable(false).focused(false).resizable(false).visible(false).build() {
                Ok(f) => {
                    // Ses coins ronds, sans compter sur la transparence : devant un
                    // plein écran, le compositeur s'arrête, et ils devenaient noirs.
                    if let Ok(g) = f.gtk_window() {
                        let taille = std::cell::Cell::new((0, 0));
                        g.connect_size_allocate(move |g, a| {
                            if taille.replace((a.width(), a.height())) == (a.width(), a.height()) { return; }
                            g.shape_combine_region(Some(&coins_ronds(a.width(), a.height(), (a.width() as f64 * 0.024) as i32)));
                        });
                    }
                    f
                }
                Err(e) => { dire(&format!("clavier : {e}")); CLAVIER.store(false, Ordering::SeqCst); return; }
            },
        };
        let _ = f.set_size(tauri::PhysicalSize::new(l as u32, h as u32));
        let en_haut = !en_bas && y > py + (ph as f64 * 0.55) as i32;
        let vy = if en_haut { py + 24 } else { py + ph - h as i32 - 24 };
        let _ = f.set_position(tauri::PhysicalPosition::new(px + (pl - l as i32) / 2, vy));
        let _ = f.show();
        let _ = a.emit_to("clavier", "clavier-ouvert", ());
    });
}

pub fn fermer_clavier(app: &tauri::AppHandle) {
    if !CLAVIER.swap(false, Ordering::SeqCst) { return; }
    let a = app.clone();
    let _ = app.run_on_main_thread(move || { if let Some(f) = a.get_webview_window("clavier") { let _ = f.hide(); } });
}

/// Une lettre (ou un mot) du petit clavier, tapée dans l'application dessous.
#[tauri::command]
pub fn console_clavier_texte(texte: String) { envoyer(Ordre::Texte(texte)); }

/// « effacer », « entree », « gauche », « droite ».
#[tauri::command]
pub fn console_clavier_touche(touche: String) { envoyer(Ordre::Touche(touche)); }

#[tauri::command]
pub fn console_clavier_fermer(app: tauri::AppHandle) { fermer_clavier(&app); }

/// La vitesse de la souris, de 40 à 250 %.
#[tauri::command]
pub fn console_souris_vitesse(vitesse: u32) { VITESSE.store(vitesse.clamp(40, 250), Ordering::Relaxed); }

/// La taille du rond, de 70 à 200 %.
#[tauri::command]
pub fn console_souris_taille(taille: u32) { GROSSEUR.store(taille.clamp(70, 200), Ordering::Relaxed); }

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn formes() {
        assert_eq!(forme_nommee("xterm"), Some(Forme::Texte));
        assert_eq!(forme_nommee("hand2"), Some(Forme::Cliquable));
        assert_eq!(forme_nommee("left_ptr"), Some(Forme::Repos));
        assert_eq!(forme_nommee(""), None);
    }

    #[test]
    fn barre_de_texte() {
        // Une barre avec ses deux petits traits, puis une flèche ordinaire.
        assert!(silhouette_texte(24, 24, |x, y| (3..21).contains(&y) && (x == 12 || ((y == 3 || y == 20) && (9..16).contains(&x)))));
        assert!(!silhouette_texte(24, 24, |x, y| y < 18 && x <= y * 2 / 3));
        assert!(!silhouette_texte(24, 24, |_, _| false));
    }

    #[test]
    fn caracteres() {
        assert_eq!(symboles_de('é'), vec![0xe9]);
        assert_eq!(symboles_de('œ'), vec![0x13bd, 0x0100_0153]);
        assert_eq!(symboles_de('ł'), vec![0x0100_0142]);
    }

    #[test]
    fn stick() {
        assert_eq!(norme(3000), 0.0);
        assert!((norme(32768) - 1.0).abs() < 1e-9);
        assert!(norme(-20000) < 0.0);
    }

    #[test]
    fn deplacement() {
        // Une seconde à fond : la même distance, quel que soit le découpage.
        let total = |tours: u32| (0..tours).map(|_| chemin(1.0, 0.0, 1.0, 1.0 / tours as f64).0).sum::<f64>();
        assert!((total(100) - ELAN_MAX).abs() < 1e-6);
        assert!((total(100) - total(37)).abs() < 1e-6);
        // Le réglage multiplie, le sens suit le stick, au repos rien ne bouge.
        assert!((chemin(1.0, 0.0, 2.0, 0.01).0 - 2.0 * chemin(1.0, 0.0, 1.0, 0.01).0).abs() < 1e-9);
        let (x, y) = chemin(-0.5, 0.5, 1.0, 0.01);
        assert!(x < 0.0 && y > 0.0 && (x + y).abs() < 1e-9);
        assert_eq!(chemin(0.0, 0.0, 1.0, 0.01), (0.0, 0.0));
        // Doux au centre : à un quart de course, bien moins d'un quart de la vitesse.
        assert!(chemin(0.25, 0.0, 1.0, 1.0).0 < ELAN_MAX * 0.05);
    }

    #[test]
    fn blocage_sans_saut() {
        assert_eq!(duree(Duration::from_millis(12)), 0.012);
        assert_eq!(duree(Duration::from_secs(3)), 0.040);
        assert!(crans(1.0, duree(Duration::from_secs(3))) <= 1.0);
        assert!((crans(-1.0, 0.012) + 0.30).abs() < 1e-9);
    }

    #[test]
    fn taille_du_rond() {
        assert!((echelle(100) - 1.15).abs() < 1e-9);
        // Le plus gros réglage tient dans la fenêtre, avec un pixel de marge.
        assert!((RAYON_MAX + LISERE / 2.0) * echelle(200) + 1.0 <= TAILLE as f64 / 2.0);
        console_souris_taille(10);
        assert_eq!(GROSSEUR.load(Ordering::Relaxed), 70);
        console_souris_taille(999);
        assert_eq!(GROSSEUR.load(Ordering::Relaxed), 200);
        console_souris_taille(100);
    }

    /// Dessiné en mémoire, sans écran : rien ne touche le bord de la fenêtre.
    #[test]
    fn rien_de_coupe() {
        let largeur = |pour_cent, defile| {
            DESSIN.with(|d| d.set(Dessin { forme: Forme::Repos, defile, appuye: false, fermeture: 0.0, echelle: echelle(pour_cent) }));
            let mut s = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, TAILLE, TAILLE).unwrap();
            { let c = gtk::cairo::Context::new(&s).unwrap(); dessiner(&c); }
            let (pas, t) = (s.stride() as usize, TAILLE as usize);
            let p = s.data().unwrap();
            let plein = |x: usize, y: usize| p[y * pas + x * 4 + 3] != 0;
            assert!((0..t).all(|i| !plein(i, 0) && !plein(i, t - 1) && !plein(0, i) && !plein(t - 1, i)));
            (0..t).filter(|x| plein(*x, t / 2)).count()
        };
        // Au milieu de l'écran, seuls comptent les deux bords et le point.
        assert!((18..=26).contains(&largeur(100, None)));
        assert!(largeur(200, Some((0, 1))) > largeur(100, Some((0, 1))));
        largeur(200, Some((1, 0)));
    }

    #[test]
    fn on_voit_a_travers_le_rond() {
        DESSIN.with(|d| d.set(Dessin { forme: Forme::Repos, defile: None, appuye: false, fermeture: 0.0, echelle: echelle(100) }));
        let r = contour();
        let m = TAILLE / 2;
        assert!(r.contains_point(m, m), "le point visé");
        assert!(r.contains_point(m + 16, m), "l'anneau");
        assert!(!r.contains_point(m + 9, m), "entre les deux, on voit dessous");
        assert!(!r.contains_point(m + 24, m) && !r.contains_point(2, 2), "ni carré autour");
        let k = coins_ronds(100, 40, 8);
        assert!(!k.contains_point(0, 0) && !k.contains_point(99, 39) && k.contains_point(50, 0) && k.contains_point(0, 20));
    }

    #[test]
    fn clic_en_douceur() {
        // Il arrive vraiment au bout : après, plus rien à redessiner.
        let mut v = 0.0;
        for _ in 0..20 { v = vers(v, 1.0); }
        assert_eq!(v, 1.0);
    }

    /// Sur un vrai serveur X (`cargo test -- --ignored`) : LIT seulement, ne
    /// bouge rien et ne tape rien. Le clavier français y a ses lettres.
    #[test]
    #[ignore]
    fn serveur_x() {
        let x = X::ouvrir().expect("serveur X");
        let (groupe, maj) = x.etat_clavier();
        println!("position {:?}, forme {:?}, groupe {groupe}, verr. maj {maj}, flèches connues {}", x.position(), x.forme(), x.connues.len());
        for c in "aAzéèàçùê19@€,.!?'œ«".chars() { println!("{c} {:?}", x.trouver(c, groupe)); }
        for c in "azé1@".chars() { assert!(x.trouver(c, groupe).is_some(), "{c}"); }
    }
}
