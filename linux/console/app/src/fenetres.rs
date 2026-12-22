//! Les fenêtres du PC, vues par le serveur X : lesquelles sont ouvertes, à qui
//! elles sont (un lanceur, une application, un jeu), les ranger en
//! arrière-plan, les ramener, leur demander de se fermer.
//!
//! On ne se fie jamais au numéro de processus d'une fenêtre : ceux de Steam et
//! de Heroic (Flatpak) sont comptés dans leur bac à sable. La classe et le
//! titre, eux, disent vrai.

use serde::Serialize;
use std::collections::HashSet;
use std::ffi::CString;
use std::os::raw::{c_int, c_long, c_uchar, c_ulong};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use x11_dl::xlib;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fenetre {
    pub id: c_ulong,
    /// Les deux noms de WM_CLASS, en minuscules, séparés par un espace.
    pub classe: String,
    pub titre: String,
    /// Une fenêtre ordinaire (ni barre, ni bureau, ni notification).
    pub normale: bool,
    pub reduite: bool,
    pub plein_ecran: bool,
    pub x: i32,
    pub y: i32,
    pub l: i32,
    pub h: i32,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Genre {
    /// La Console, son navigateur, son clavier.
    Console,
    /// Steam, Epic, Heroic : ils préparent le jeu, on ne les montre pas.
    Lanceur,
    /// Steam Big Picture : fait pour la manette, elle lui reste.
    GrandEcran,
    /// Une étape de l'éditeur (EA, Ubisoft…) : elle peut attendre une réponse.
    Guichet,
    /// Une petite fenêtre de passage (anti-triche) : jamais « le jeu ».
    Passage,
    Autre,
}

const GUICHETS: &[&str] = &["ea app", "ea desktop", "origin", "ubisoft connect", "uplay", "rockstar games launcher", "battle.net", "2k launcher", "bethesda.net", "minecraft launcher"];
const PASSAGES: &[&str] = &["easyanticheat", "easy anti-cheat", "battleye", "crashreport", "crash reporter", "wine mono", "protonfixes"];

/// Le lanceur à qui appartient cette classe de fenêtre.
pub fn lanceur(classe: &str) -> Option<&'static str> {
    let mots: Vec<&str> = classe.split_whitespace().collect();
    let a = |m: &str| mots.contains(&m);
    if a("steam") || a("steamwebhelper") { Some("steam") }
    else if mots.iter().any(|m| m.starts_with("epicgameslauncher")) { Some("epic") }
    else if a("heroic") || a("com.heroicgameslauncher.hgl") { Some("heroic") }
    else { None }
}

impl Fenetre {
    pub fn genre(&self) -> Genre {
        let t = self.titre.to_lowercase();
        if self.classe.contains("grenos-console") { return Genre::Console; }
        if lanceur(&self.classe).is_some() {
            return if t.contains("big picture") { Genre::GrandEcran } else { Genre::Lanceur };
        }
        if PASSAGES.iter().any(|p| t.contains(p) || self.classe.contains(p)) { return Genre::Passage; }
        if GUICHETS.iter().any(|g| t == *g || t.starts_with(&format!("{g} "))) { return Genre::Guichet; }
        Genre::Autre
    }

    /// Le lanceur demande de se connecter : sans réponse, rien ne se lancera.
    pub fn demande_connexion(&self) -> bool {
        let t = self.titre.to_lowercase();
        self.genre() == Genre::Lanceur
            && ["sign in", "connexion à steam", "se connecter", "login", "log in"].iter().any(|m| t.contains(m))
    }
}

/// Nos connexions : une fenêtre peut disparaître entre deux questions, et le
/// serveur répond alors par une erreur. Sur NOS connexions, elle est sans
/// conséquence ; sur les autres, le gestionnaire de GTK la reçoit comme avant.
static MIENNES: [AtomicUsize; 8] = [const { AtomicUsize::new(0) }; 8];
static AVANT: AtomicUsize = AtomicUsize::new(0);

type Gestion = unsafe extern "C" fn(*mut xlib::Display, *mut xlib::XErrorEvent) -> c_int;

unsafe extern "C" fn erreur(d: *mut xlib::Display, e: *mut xlib::XErrorEvent) -> c_int {
    if MIENNES.iter().any(|m| m.load(Ordering::SeqCst) == d as usize) { return 0; }
    let avant = AVANT.load(Ordering::SeqCst);
    if avant == 0 { return 0; }
    // SAFETY : la valeur vient de XSetErrorHandler, c'est cette fonction-là.
    unsafe { std::mem::transmute::<usize, Gestion>(avant)(d, e) }
}

/// Les écrans du PC (x, y, largeur, hauteur), tenus à jour par suivi.rs.
pub static ECRANS: Mutex<Vec<(i32, i32, i32, i32)>> = Mutex::new(Vec::new());

/// Un jeu « sans bordure » couvre un écran sans se dire en plein écran.
fn couvre(x: i32, y: i32, l: i32, h: i32) -> bool {
    ECRANS.lock().unwrap().iter().any(|&(ex, ey, el, eh)| x <= ex && y <= ey && x + l >= ex + el && y + h >= ey + eh)
}

pub struct Ecran { x: xlib::Xlib, d: *mut xlib::Display, racine: c_ulong, place: usize }

impl Drop for Ecran {
    fn drop(&mut self) {
        // SAFETY : notre connexion, fermée une fois.
        unsafe { (self.x.XCloseDisplay)(self.d); }
        MIENNES[self.place].store(0, Ordering::SeqCst);
    }
}

impl Ecran {
    pub fn ouvrir() -> Option<Ecran> {
        let x = xlib::Xlib::open().ok()?;
        // SAFETY : une connexion à soi, employée par un seul fil à la fois.
        unsafe {
            let d = (x.XOpenDisplay)(std::ptr::null());
            if d.is_null() { return None; }
            let Some(place) = MIENNES.iter().position(|m| m.compare_exchange(0, d as usize, Ordering::SeqCst, Ordering::SeqCst).is_ok()) else {
                (x.XCloseDisplay)(d);
                return None;
            };
            if let Some(g) = (x.XSetErrorHandler)(Some(erreur)) {
                if g as usize != erreur as *const () as usize { AVANT.store(g as usize, Ordering::SeqCst); }
            }
            let racine = (x.XDefaultRootWindow)(d);
            Some(Ecran { x, d, racine, place })
        }
    }

    fn atome(&self, nom: &str) -> c_ulong {
        let n = CString::new(nom).unwrap();
        // SAFETY : un nom terminé par zéro.
        unsafe { (self.x.XInternAtom)(self.d, n.as_ptr(), 0) }
    }

    fn propriete(&self, f: c_ulong, nom: &str) -> (i32, Vec<u8>, Vec<c_ulong>) {
        let (mut genre, mut format, mut n, mut reste, mut p) = (0, 0, 0, 0, std::ptr::null_mut::<c_uchar>());
        // SAFETY : le tampon rendu est lu selon son format, puis libéré.
        unsafe {
            let ok = (self.x.XGetWindowProperty)(self.d, f, self.atome(nom), 0, 4096, 0, xlib::AnyPropertyType as c_ulong,
                &mut genre, &mut format, &mut n, &mut reste, &mut p);
            if ok != 0 || p.is_null() { return (0, vec![], vec![]); }
            let r = match format {
                8 => (8, std::slice::from_raw_parts(p, n as usize).to_vec(), vec![]),
                32 => (32, vec![], std::slice::from_raw_parts(p as *const c_ulong, n as usize).to_vec()),
                f => (f, vec![], vec![]),
            };
            (self.x.XFree)(p as *mut _);
            r
        }
    }

    fn texte(&self, f: c_ulong, nom: &str) -> String {
        String::from_utf8_lossy(&self.propriete(f, nom).1).replace('\0', " ").trim().to_string()
    }

    /// Un gestionnaire de fenêtres est-il là ?
    pub fn gestionnaire(&self) -> bool {
        !self.propriete(self.racine, "_NET_SUPPORTING_WM_CHECK").2.is_empty()
    }

    pub fn active(&self) -> c_ulong {
        self.propriete(self.racine, "_NET_ACTIVE_WINDOW").2.first().copied().unwrap_or(0)
    }

    pub fn lire(&self, id: c_ulong) -> Option<Fenetre> {
        let mut a: xlib::XWindowAttributes = unsafe { std::mem::zeroed() };
        let (mut x, mut y, mut enfant) = (0, 0, 0);
        // SAFETY : lecture ; une fenêtre partie rend zéro.
        unsafe {
            if (self.x.XGetWindowAttributes)(self.d, id, &mut a) == 0 { return None; }
            (self.x.XTranslateCoordinates)(self.d, id, self.racine, 0, 0, &mut x, &mut y, &mut enfant);
        }
        let types = self.propriete(id, "_NET_WM_WINDOW_TYPE").2;
        let sortes = ["_NET_WM_WINDOW_TYPE_NORMAL", "_NET_WM_WINDOW_TYPE_DIALOG", "_NET_WM_WINDOW_TYPE_UTILITY"].map(|n| self.atome(n));
        let etats = self.propriete(id, "_NET_WM_STATE").2;
        let mut titre = self.texte(id, "_NET_WM_NAME");
        if titre.is_empty() { titre = self.texte(id, "WM_NAME"); }
        Some(Fenetre {
            id, titre, classe: self.texte(id, "WM_CLASS").to_lowercase(),
            normale: types.first().is_none_or(|t| sortes.contains(t)),
            // WM_STATE : 1 à l'écran, 3 réduite.
            reduite: self.propriete(id, "WM_STATE").2.first() == Some(&3),
            plein_ecran: etats.contains(&self.atome("_NET_WM_STATE_FULLSCREEN")) || couvre(x, y, a.width, a.height),
            x, y, l: a.width, h: a.height,
        })
    }

    /// Les fenêtres ordinaires, la plus haute en dernier.
    pub fn toutes(&self) -> Vec<Fenetre> {
        let (_, _, mut ids) = self.propriete(self.racine, "_NET_CLIENT_LIST_STACKING");
        if ids.is_empty() { ids = self.propriete(self.racine, "_NET_CLIENT_LIST").2; }
        ids.into_iter().filter_map(|i| self.lire(i)).filter(|f| f.normale).collect()
    }

    fn message(&self, f: c_ulong, nom: &str, donnees: [c_long; 5]) {
        // SAFETY : un message ordinaire au gestionnaire de fenêtres (EWMH).
        unsafe {
            let mut e: xlib::XEvent = std::mem::zeroed();
            e.client_message = xlib::XClientMessageEvent {
                type_: xlib::ClientMessage, serial: 0, send_event: 1, display: self.d, window: f,
                message_type: self.atome(nom), format: 32, data: xlib::ClientMessageData::from(donnees),
            };
            (self.x.XSendEvent)(self.d, self.racine, 0, xlib::SubstructureRedirectMask | xlib::SubstructureNotifyMask, &mut e);
            (self.x.XSync)(self.d, 0);
        }
    }

    /// Ramener une fenêtre devant (même réduite), avec le focus. « 2 » : la
    /// demande vient de la personne, pas de l'application.
    pub fn activer(&self, f: c_ulong) { self.message(f, "_NET_ACTIVE_WINDOW", [2, 0, 0, 0, 0]); }

    pub fn agrandir(&self, f: c_ulong) {
        let (h, v) = (self.atome("_NET_WM_STATE_MAXIMIZED_HORZ"), self.atome("_NET_WM_STATE_MAXIMIZED_VERT"));
        self.message(f, "_NET_WM_STATE", [1, h as c_long, v as c_long, 2, 0]);
    }

    pub fn deplacer(&self, f: c_ulong, x: i32, y: i32) {
        // SAFETY : une demande au gestionnaire de fenêtres, sur notre connexion.
        unsafe { (self.x.XMoveWindow)(self.d, f, x, y); (self.x.XFlush)(self.d); }
    }

    /// « Montrer le bureau » (Win+D) est-il en cours ?
    fn bureau_montre(&self) -> bool { self.propriete(self.racine, "_NET_SHOWING_DESKTOP").2.first() == Some(&1) }

    /// Dormir jusqu'à ce qu'on montre le bureau, puis remettre toutes les
    /// fenêtres si `annuler` le veut. Ne rend la main que si l'écran est perdu.
    pub fn garder_du_bureau(&self, annuler: impl Fn() -> bool) {
        let guette = self.atome("_NET_SHOWING_DESKTOP");
        // SAFETY : notre connexion, à ce seul fil ; on n'écoute que les
        // propriétés de la fenêtre racine.
        unsafe {
            (self.x.XSelectInput)(self.d, self.racine, xlib::PropertyChangeMask);
            let mut e: xlib::XEvent = std::mem::zeroed();
            loop {
                if self.bureau_montre() && annuler() { self.message(self.racine, "_NET_SHOWING_DESKTOP", [0; 5]); }
                loop {
                    (self.x.XNextEvent)(self.d, &mut e);
                    if e.get_type() == xlib::PropertyNotify && e.property.atom == guette { break; }
                }
            }
        }
    }

    /// Placer une fenêtre et lui donner sa taille.
    pub fn poser(&self, f: c_ulong, x: i32, y: i32, l: i32, h: i32) {
        // SAFETY : une demande au gestionnaire de fenêtres, sur notre connexion.
        unsafe { (self.x.XMoveResizeWindow)(self.d, f, x, y, l.max(1) as u32, h.max(1) as u32); (self.x.XFlush)(self.d); }
    }

    /// Lui demander de se fermer, comme sa croix.
    pub fn fermer(&self, f: c_ulong) { self.message(f, "_NET_CLOSE_WINDOW", [0, 2, 0, 0, 0]); }

    pub fn reduire(&self, f: c_ulong) {
        // SAFETY : un message au gestionnaire de fenêtres.
        unsafe { (self.x.XIconifyWindow)(self.d, f, (self.x.XDefaultScreen)(self.d)); (self.x.XSync)(self.d, 0); }
    }

    pub fn souris(&self) -> (i32, i32) {
        let (mut r, mut e, mut x, mut y, mut a, mut b, mut m) = (0, 0, 0, 0, 0, 0, 0);
        // SAFETY : lecture.
        unsafe { (self.x.XQueryPointer)(self.d, self.racine, &mut r, &mut e, &mut x, &mut y, &mut a, &mut b, &mut m); }
        (x, y)
    }

    /// La taille de tout l'espace (tous les écrans).
    pub fn taille(&self) -> (i32, i32) {
        // SAFETY : lecture.
        unsafe { let e = (self.x.XDefaultScreen)(self.d); ((self.x.XDisplayWidth)(self.d, e), (self.x.XDisplayHeight)(self.d, e)) }
    }

    /// Remettre à l'écran une fenêtre réduite, sans lui donner le focus.
    /// Openbox le donne d'office à ce qui revient ; le lui reprendre aussitôt
    /// ferait se réduire le jeu encore une fois. Le temps de revenir, la
    /// fenêtre dit donc qu'elle n'en veut pas (WM_HINTS, WM_PROTOCOLS), puis
    /// retrouve exactement ce qu'elle disait.
    pub fn remontrer(&self, f: c_ulong) {
        let (indices, protocoles) = (self.propriete(f, "WM_HINTS").2, self.propriete(f, "WM_PROTOCOLS").2);
        let prend = self.atome("WM_TAKE_FOCUS");
        let mut muets = if indices.len() >= 9 { indices.clone() } else { vec![0; 9] };
        muets[0] |= 1; // InputHint
        muets[1] = 0; // « je ne prends pas le focus »
        let sans: Vec<c_ulong> = protocoles.iter().copied().filter(|p| *p != prend).collect();
        self.ecrire(f, "WM_HINTS", "WM_HINTS", &muets);
        self.ecrire(f, "WM_PROTOCOLS", "ATOM", &sans);
        // SAFETY : une demande au gestionnaire de fenêtres.
        unsafe { (self.x.XSync)(self.d, 0); (self.x.XMapWindow)(self.d, f); (self.x.XSync)(self.d, 0); }
        std::thread::sleep(std::time::Duration::from_millis(150));
        if indices.is_empty() { muets[1] = 1; self.ecrire(f, "WM_HINTS", "WM_HINTS", &muets); } else { self.ecrire(f, "WM_HINTS", "WM_HINTS", &indices); }
        self.ecrire(f, "WM_PROTOCOLS", "ATOM", &protocoles);
        // La fenêtre qu'on regardait repasse devant le jeu.
        let active = self.active();
        if active != 0 && active != f {
            // SAFETY : idem.
            unsafe { (self.x.XRaiseWindow)(self.d, active); (self.x.XSync)(self.d, 0); }
        }
    }

    fn ecrire(&self, f: c_ulong, nom: &str, genre: &str, valeurs: &[c_ulong]) {
        // SAFETY : une propriété de 32 bits, donnée en « long » comme le veut Xlib.
        unsafe {
            (self.x.XChangeProperty)(self.d, f, self.atome(nom), self.atome(genre), 32, xlib::PropModeReplace,
                valeurs.as_ptr() as *const c_uchar, valeurs.len() as c_int);
        }
    }
}

/// Ce qu'on attend de voir s'ouvrir.
pub enum Cible<'a> {
    Jeu { origine: &'a str, id: &'a str },
    /// Une application : un mot de sa classe (« spotify », « firefox »…).
    Appli { classe: &'a str },
}

#[derive(Debug, PartialEq, Clone)]
pub enum Trouvee {
    /// La voilà : on l'affiche.
    Oui(c_ulong),
    /// Quelque chose qui peut attendre une réponse (petite fenêtre, EA, Ubisoft…).
    PeutEtre(c_ulong),
    Non,
}

/// Parmi les fenêtres du moment, celle qu'on attend. `deja` : celles d'avant.
pub fn chercher(fenetres: &[Fenetre], deja: &HashSet<c_ulong>, cible: &Cible, grand: (i32, i32)) -> Trouvee {
    let mut peut_etre = Trouvee::Non;
    // Un jeu réduit compte aussi : il l'a fait tout seul en perdant le focus, et
    // on le ramène.
    for f in fenetres.iter().rev().filter(|f| !f.reduite || (matches!(cible, Cible::Jeu { .. }) && f.genre() == Genre::Autre)) {
        let neuve = !deja.contains(&f.id);
        match cible {
            Cible::Appli { classe } => {
                if f.genre() == Genre::Console { continue; }
                let elle = !classe.is_empty() && f.classe.contains(&classe.to_lowercase());
                if elle && neuve { return Trouvee::Oui(f.id); }
                // Déjà ouverte avant : une neuve arrive peut-être encore.
                if elle { peut_etre = Trouvee::PeutEtre(f.id); }
                else if neuve && matches!(f.genre(), Genre::Autre | Genre::Guichet) { peut_etre = Trouvee::PeutEtre(f.id); }
            }
            Cible::Jeu { origine, id } => {
                // Proton nomme la fenêtre d'après le jeu : steam_app_252950.
                let nommee = *origine == "steam" && f.classe.split_whitespace().any(|m| m == format!("steam_app_{id}"));
                if !neuve && !nommee { continue; }
                match f.genre() {
                    Genre::Autre if f.plein_ecran || (f.l >= grand.0 && f.h >= grand.1) => return Trouvee::Oui(f.id),
                    Genre::Autre | Genre::Guichet if f.l > 80 && f.h > 60 => peut_etre = Trouvee::PeutEtre(f.id),
                    _ => {}
                }
            }
        }
    }
    peut_etre
}

#[cfg(test)]
mod essais {
    use super::*;

    fn f(id: c_ulong, classe: &str, titre: &str, l: i32, h: i32) -> Fenetre {
        Fenetre { id, classe: classe.into(), titre: titre.into(), normale: true, l, h, ..Default::default() }
    }

    #[test]
    fn genres() {
        assert_eq!(f(1, "steamwebhelper steam", "Steam", 1200, 800).genre(), Genre::Lanceur);
        assert_eq!(f(1, "steamwebhelper steam", "Steam Big Picture Mode", 1920, 1080).genre(), Genre::GrandEcran);
        assert_eq!(f(1, "epicgameslauncher epicgameslauncher", "Epic Games Launcher", 1200, 800).genre(), Genre::Lanceur);
        assert_eq!(f(1, "steam_app_252950 steam_app_252950", "Rocket League", 1920, 1080).genre(), Genre::Autre);
        assert_eq!(f(1, "steam_app_1 steam_app_1", "EA app", 1100, 800).genre(), Genre::Guichet);
        // Un jeu dont le nom commence pareil n'est pas un guichet.
        assert_eq!(f(1, "original original", "Originals", 1920, 1080).genre(), Genre::Autre);
        assert_eq!(f(1, "grenos-console grenos-console", "grenOS Console", 1920, 1080).genre(), Genre::Console);
        assert!(f(1, "steamwebhelper steam", "Sign in to Steam", 700, 400).demande_connexion());
        assert!(!f(1, "steamwebhelper steam", "Steam", 700, 400).demande_connexion());
    }

    #[test]
    fn le_jeu_pas_son_lanceur() {
        let grand = (960, 540);
        let deja = HashSet::from([1]);
        let jeu = Cible::Jeu { origine: "steam", id: "252950" };
        let steam = f(2, "steamwebhelper steam", "Steam", 1600, 900);
        assert_eq!(chercher(&[steam.clone()], &deja, &jeu, grand), Trouvee::Non);
        let eac = f(3, "steam_app_252950", "EasyAntiCheat", 1000, 600);
        assert_eq!(chercher(&[steam.clone(), eac], &deja, &jeu, grand), Trouvee::Non);
        let petite = f(4, "steam_app_252950", "Rocket League", 400, 300);
        assert_eq!(chercher(&[steam.clone(), petite.clone()], &deja, &jeu, grand), Trouvee::PeutEtre(4));
        let vraie = f(5, "steam_app_252950", "Rocket League", 1920, 1080);
        assert_eq!(chercher(&[vraie.clone(), petite, steam], &deja, &jeu, grand), Trouvee::Oui(5));
        // Réduit tout seul en route : c'est lui quand même.
        assert_eq!(chercher(&[Fenetre { reduite: true, ..vraie.clone() }], &deja, &jeu, grand), Trouvee::Oui(5));
        // Déjà là avant : seulement si c'est ce jeu-là.
        assert_eq!(chercher(&[f(1, "firefox", "Web", 1920, 1080)], &deja, &jeu, grand), Trouvee::Non);
        assert_eq!(chercher(&[Fenetre { id: 1, ..vraie }], &deja, &jeu, grand), Trouvee::Oui(1));
    }

    #[test]
    fn une_application() {
        let deja = HashSet::from([1]);
        let c = Cible::Appli { classe: "spotify" };
        assert_eq!(chercher(&[f(1, "spotify spotify", "Spotify", 800, 600)], &deja, &c, (9, 9)), Trouvee::PeutEtre(1));
        assert_eq!(chercher(&[f(2, "spotify spotify", "Spotify", 800, 600)], &deja, &c, (9, 9)), Trouvee::Oui(2));
        assert_eq!(chercher(&[f(7, "autre", "x", 800, 600)], &deja, &c, (9, 9)), Trouvee::PeutEtre(7));
    }
}
