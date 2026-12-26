//! LE DOCK QUI SE CACHE (25 décembre).
//!
//! Grenofar : « fais comme Apple. En bas, quand on passe la souris, on peut
//! apercevoir un trait blanc assez large ; quand on passe dessus, le dock
//! apparaît ; dès qu'on repart, ça attend un peu et ça remet comme avant ».
//! Puis : « il sort au-dessus de l'application », « il faut attendre
//! 3 secondes la souris à l'extérieur », « une animation qui passe de barre en
//! dock », et : « s'il y a des boutons en bas derrière le dock, on ne peut
//! juste pas cliquer dessus ».
//!
//! LES BOUTONS DU BAS RESTENT CLIQUABLES. Tout est construit autour de ça :
//!
//! - Le dock caché ne réserve plus de place, se peint transparent et n'a plus de
//!   zone de clic. Le trait est un dessin, sans zone de clic non plus.
//! - Ce qui sent la souris est une bande invisible de 2 px, tout au bord. Dès
//!   qu'elle est touchée elle s'EFFACE : un clic donné au ras de l'écran va
//!   donc à l'application, et il annule la sortie du dock.
//! - Le dock sorti par-dessus un bouton : un clic à côté, dans l'application,
//!   le range tout de suite, sans attendre les trois secondes.
//!
//! CE QUE ÇA COÛTE. Dock caché : rien, aucune minuterie, le serveur X nous
//! réveille quand la souris touche le bord. On ne regarde le pointeur que
//! pendant que le trait ou le dock se voient, et on ne dessine que pendant
//! l'animation (un quart de seconde).
//!
//! QUAND UN JEU COUPE LA TRANSPARENCE. Roblox, et bien des jeux, demandent au
//! compositeur de s'effacer pour gagner des images par seconde. picom le fait
//! alors pour TOUS les écrans : ce qui est transparent devient noir, même sur
//! l'écran d'à côté (rectangle noir vu chez Grenofar le 25 décembre). Le dock et
//! le trait sont donc découpés à leur forme tant que ça dure (`direct`).
//!
//! SANS COMPOSITEUR (machine virtuelle, picom absent), pas de transparence :
//! le dock reste affiché comme avant.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::prelude::*;
use gtk::{cairo, glib};
use x11rb::connection::Connection;
use x11rb::protocol::composite::ConnectionExt as _;
use x11rb::protocol::xinput::{self, ConnectionExt as _, XIEventMask};
use x11rb::protocol::xproto::{
    ChangeWindowAttributesAux, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, EventMask, ImageFormat, KeyButMask, MapState, StackMode, Window,
    WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

use crate::{chemin_arrondi, dire, rectangles_arrondis, theme, RAYON_COINS};

// ---- Les décisions (aucune fenêtre ici : tout se teste) ------------------------

/// La souris hors du dock aussi longtemps, et il se range.
pub const ATTENTE_DEHORS: u64 = 3000;
/// Le trait, plus rien ne le visant, s'efface après ce temps.
pub const TRAIT_RESTE: u64 = 1800;
/// Rester sur le trait aussi longtemps le fait devenir le dock. Assez court
/// pour ne pas se sentir, assez long pour qu'un passage ne l'ouvre pas.
pub const SEJOUR: u64 = 150;
/// Pareil avec un bouton tenu : on apporte peut-être une application au dock.
pub const SEJOUR_TENU: u64 = 700;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Rien à l'écran ; la bande du bord est tendue.
    Range,
    /// Rien à l'écran, mais la souris est encore au bord : on attend qu'elle
    /// le quitte pour tendre la bande.
    Attente,
    /// Le trait se voit.
    Trait,
    /// Le dock est sorti.
    Sorti,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ordre {
    Rien,
    MontrerTrait,
    EffacerTrait,
    Sortir,
    Rentrer,
    TendreLaBande,
}

/// Ce qu'on voit de la souris à un instant.
#[derive(Clone, Copy, Debug, Default)]
pub struct Regard {
    pub au_bord: bool,
    pub sur_trait: bool,
    pub sur_dock: bool,
    /// Un bouton de la souris est tenu, là, maintenant.
    pub bouton: bool,
    /// On a cliqué depuis le dernier regard. Un appui sur un pavé tactile dure
    /// 10 ms : regarder toutes les 40 ms le manquait.
    pub clic: bool,
    /// Un menu ou un aperçu du dock est ouvert : il ne se range pas dessous.
    pub occupe: bool,
}

pub struct Logique {
    pub phase: Phase,
    /// Depuis quand la souris est sur le trait.
    sur: Option<u64>,
    /// Depuis quand elle est hors du dock.
    dehors: Option<u64>,
    /// Depuis quand un bouton est tenu, hors du dock.
    appui: Option<u64>,
    /// La dernière fois que le trait servait à quelque chose.
    utile: u64,
    /// On a cliqué au bord (ou un jeu est en plein écran) : pas de dock tant
    /// que la souris n'en est pas repartie.
    renonce: bool,
}

impl Logique {
    pub fn nouvelle() -> Logique {
        Logique { phase: Phase::Sorti, sur: None, dehors: None, appui: None, utile: 0, renonce: false }
    }

    /// La souris vient de toucher le bord du bas.
    pub fn toucher(&mut self, t: u64, plein_ecran: bool) -> Ordre {
        if self.phase != Phase::Range {
            return Ordre::Rien;
        }
        self.sur = None;
        self.appui = None;
        self.renonce = plein_ecran;
        self.utile = t;
        if plein_ecran {
            self.phase = Phase::Attente;
            return Ordre::Rien;
        }
        self.phase = Phase::Trait;
        Ordre::MontrerTrait
    }

    /// Le dock doit être là (la touche Windows ouvre son menu).
    pub fn sortir(&mut self) -> Ordre {
        self.dehors = None;
        self.appui = None;
        if self.phase == Phase::Sorti {
            return Ordre::Rien;
        }
        self.phase = Phase::Sorti;
        Ordre::Sortir
    }

    pub fn regarder(&mut self, t: u64, r: Regard) -> Ordre {
        match self.phase {
            Phase::Range => Ordre::Rien,
            Phase::Attente => {
                if !r.au_bord {
                    self.renonce = false;
                    self.phase = Phase::Range;
                    return Ordre::TendreLaBande;
                }
                if r.sur_trait && !r.bouton && !self.renonce {
                    self.phase = Phase::Trait;
                    self.sur = Some(t);
                    self.utile = t;
                    return Ordre::MontrerTrait;
                }
                Ordre::Rien
            }
            Phase::Trait => {
                if !r.au_bord {
                    self.renonce = false;
                    self.appui = None;
                } else if r.bouton {
                    self.appui.get_or_insert(t);
                } else if self.appui.take().is_some() || r.clic {
                    // Cliqué au ras de l'écran : c'était pour l'application.
                    self.renonce = true;
                    self.sur = None;
                    self.phase = Phase::Attente;
                    return Ordre::EffacerTrait;
                }
                if r.sur_trait && !self.renonce {
                    self.utile = t;
                    let depuis = *self.sur.get_or_insert(t);
                    let pret = match self.appui {
                        Some(a) => t.saturating_sub(a.max(depuis)) >= SEJOUR_TENU,
                        None => t.saturating_sub(depuis) >= SEJOUR,
                    };
                    if pret {
                        return self.sortir();
                    }
                    return Ordre::Rien;
                }
                self.sur = None;
                if t.saturating_sub(self.utile) >= TRAIT_RESTE {
                    self.phase = Phase::Attente;
                    return Ordre::EffacerTrait;
                }
                Ordre::Rien
            }
            Phase::Sorti => {
                if r.sur_dock || r.occupe {
                    self.dehors = None;
                    self.appui = None;
                    return Ordre::Rien;
                }
                let depuis = *self.dehors.get_or_insert(t);
                if r.bouton {
                    // Tenu : une application qu'on glisse vers le dock, peut-être.
                    self.appui.get_or_insert(t);
                    return Ordre::Rien;
                }
                let clic = self.appui.take().is_some() || r.clic;
                if clic || t.saturating_sub(depuis) >= ATTENTE_DEHORS {
                    self.phase = Phase::Trait;
                    self.sur = None;
                    self.dehors = None;
                    self.renonce = clic && r.au_bord;
                    self.utile = t;
                    return Ordre::Rentrer;
                }
                Ordre::Rien
            }
        }
    }

    /// Dans combien de millisecondes regarder encore ; rien : pas la peine.
    pub fn periode(&self) -> Option<u64> {
        match self.phase {
            Phase::Range => None,
            Phase::Attente => Some(200),
            Phase::Trait => Some(40),
            Phase::Sorti if self.dehors.is_some() => Some(40),
            Phase::Sorti => Some(120),
        }
    }
}

/// Le trait est-il noir ? `clarte` : celle du fond, de 0 à 1. Entre les deux
/// seuils on garde la couleur du moment, sinon il clignoterait sur un gris.
pub fn trait_noir(clarte: f64, avant: Option<bool>) -> bool {
    match avant {
        Some(true) => clarte > 0.48,
        Some(false) => clarte > 0.60,
        None => clarte > 0.54,
    }
}

/// La clarté moyenne (0 à 1) d'une image B G R X.
pub fn clarte(octets: &[u8]) -> Option<f64> {
    let n = octets.len() / 4;
    if n == 0 {
        return None;
    }
    let somme: f64 = octets
        .chunks_exact(4)
        .map(|p| 0.0722 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.2126 * p[2] as f64)
        .sum();
    Some(somme / n as f64 / 255.0)
}

/// Départ et arrivée en douceur.
pub fn adoucir(p: f64) -> f64 {
    let p = p.clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

fn entre(a: f64, b: f64, k: f64) -> f64 {
    a + (b - a) * k
}

fn avancer(valeur: f64, cible: f64, pas: f64) -> f64 {
    if valeur < cible { (valeur + pas).min(cible) } else { (valeur - pas).max(cible) }
}

// ---- Le bord de l'écran, parlé en X --------------------------------------------

/// Épaisseur de la bande invisible.
const BANDE: i32 = 2;
/// « Au bord » : à moins de tant de pixels du bas (le trait et son air).
const ZONE_BORD: i32 = 16;

struct Bord {
    conn: RustConnection,
    racine: Window,
    bande: Window,
    /// La fenêtre où picom peint tout l'écran (voir `direct`).
    superposition: Cell<Option<Window>>,
}

impl Bord {
    fn poser((ox, oy, l, h): (i32, i32, i32, i32)) -> Option<Bord> {
        let (conn, numero) = x11rb::connect(None).ok()?;
        let racine = conn.setup().roots.get(numero)?.root;
        let bande = conn.generate_id().ok()?;
        // INPUT_ONLY : elle n'a pas de pixels. Un jeu en plein écran garde donc
        // son accès direct à l'écran, elle ne le recouvre pas.
        conn.create_window(
            0, bande, racine, ox as i16, (oy + h - BANDE) as i16, l as u16, BANDE as u16, 0,
            WindowClass::INPUT_ONLY, 0,
            &CreateWindowAux::new().override_redirect(1).event_mask(EventMask::ENTER_WINDOW),
        )
        .ok()?;
        // Les événements « bruts » de XInput 2 : les clics donnés n'importe où,
        // sans les prendre à personne.
        conn.xinput_xi_query_version(2, 2).ok()?.reply().ok()?;
        conn.composite_query_version(0, 4).ok()?.reply().ok()?;
        conn.flush().ok()?;
        Some(Bord { conn, racine, bande, superposition: Cell::new(None) })
    }

    /// Être prévenu des clics : seulement pendant que le trait ou le dock se
    /// voient. Rangé, on n'est réveillé par rien, même dans un jeu.
    fn ecouter_les_clics(&self, oui: bool) {
        let masque = if oui { XIEventMask::RAW_BUTTON_PRESS } else { XIEventMask::from(0u32) };
        let tous = u16::from(xinput::Device::ALL_MASTER);
        let _ = self.conn.xinput_xi_select_events(self.racine, &[xinput::EventMask { deviceid: tous, mask: vec![masque] }]);
        let _ = self.conn.flush();
    }

    fn tendre(&self) {
        let _ = self.conn.configure_window(self.bande, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE));
        let _ = self.conn.map_window(self.bande);
        let _ = self.conn.flush();
    }

    fn effacer(&self) {
        let _ = self.conn.unmap_window(self.bande);
        let _ = self.conn.flush();
    }

    /// Le fond de cette fenêtre : transparent, et non « rien ». Le serveur X
    /// remplit avec lui ce qui se découvre, avant que GTK ne repeigne ; « rien »
    /// laissait voir un rectangle noir le temps d'une image.
    fn fond_transparent(&self, fenetre: &gtk::Window) {
        if let Some(Ok(f)) = fenetre.window().map(|f| f.downcast::<gdkx11::X11Window>()) {
            let _ = self.conn.change_window_attributes(f.xid() as u32, &ChangeWindowAttributesAux::new().background_pixel(0));
            let _ = self.conn.flush();
        }
    }

    /// Vide la file : la souris est-elle entrée dans la bande, a-t-on cliqué,
    /// le compositeur s'est-il effacé ou est-il revenu ?
    fn evenements(&self) -> (bool, bool, bool) {
        let (mut touchee, mut clic, mut transparence) = (false, false, false);
        while let Ok(Some(ev)) = self.conn.poll_for_event() {
            match ev {
                Event::EnterNotify(e) => touchee |= e.event == self.bande,
                // 1, 2, 3 : les vrais boutons ; au-delà, la molette.
                Event::XinputRawButtonPress(e) => clic |= (1..=3).contains(&e.detail),
                Event::MapNotify(e) => transparence |= Some(e.window) == self.superposition.get(),
                Event::UnmapNotify(e) => transparence |= Some(e.window) == self.superposition.get(),
                _ => {}
            }
        }
        (touchee, clic, transparence)
    }

    /// Le compositeur s'est-il effacé ? Il peint sur une fenêtre posée devant
    /// tout l'écran, et la ferme quand il cède la main : on regarde donc si elle
    /// est ouverte, et on demande à être prévenu quand ça change. On la rend
    /// aussitôt nommée : la garder l'empêcherait de disparaître avec picom.
    fn direct(&self) -> bool {
        for _ in 0..2 {
            let fenetre = self.superposition.get().or_else(|| {
                let r = self.conn.composite_get_overlay_window(self.racine).ok()?.reply().ok()?;
                let _ = self.conn.composite_release_overlay_window(self.racine);
                let guet = ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
                let _ = self.conn.change_window_attributes(r.overlay_win, &guet);
                self.superposition.set(Some(r.overlay_win));
                Some(r.overlay_win)
            });
            let Some(fenetre) = fenetre else { return false };
            if let Some(a) = self.conn.get_window_attributes(fenetre).ok().and_then(|c| c.reply().ok()) {
                return a.map_state != MapState::VIEWABLE;
            }
            // picom a redémarré : ce n'est plus la même.
            self.superposition.set(None);
        }
        false
    }

    /// Où est la souris, et si un de ses boutons est tenu.
    fn souris(&self) -> Option<(i32, i32, bool)> {
        let r = self.conn.query_pointer(self.racine).ok()?.reply().ok()?;
        let boutons = KeyButMask::BUTTON1 | KeyButMask::BUTTON2 | KeyButMask::BUTTON3;
        Some((r.root_x as i32, r.root_y as i32, u16::from(r.mask) & u16::from(boutons) != 0))
    }

    /// La clarté de ce que l'écran montre dans ce rectangle.
    fn clarte(&self, x: i32, y: i32, l: i32, h: i32) -> Option<f64> {
        let image = self
            .conn
            .get_image(ImageFormat::Z_PIXMAP, self.racine, x as i16, y as i16, l as u16, h as u16, !0)
            .ok()?
            .reply()
            .ok()?;
        if image.depth < 24 { None } else { clarte(&image.data) }
    }
}

// ---- Le dessin -------------------------------------------------------------------

const TRAIT_LARGEUR: f64 = 180.0;
const TRAIT_EPAISSEUR: f64 = 5.0;
/// L'air sous le trait. Les 4 dernières lignes de l'écran restent libres :
/// c'est là qu'on lit la couleur du fond, trait ou dock affichés ou non.
const TRAIT_MARGE: f64 = 6.0;
const LIGNES_LUES: i32 = 4;

const DUREE_MORPHOSE: f64 = 0.28;
const DUREE_FONDU: f64 = 0.22;
const DUREE_TEINTE: f64 = 0.20;

struct Dessin {
    /// 0 : le trait ; 1 : le dock.
    p: f64,
    cible: f64,
    opacite: f64,
    cible_opacite: f64,
    /// 0 : trait blanc ; 1 : trait noir.
    teinte: f64,
    cible_teinte: f64,
    /// L'image du dock, prise au début de l'animation.
    image: Option<cairo::ImageSurface>,
    dock: (f64, f64),
    marge_dock: f64,
    fond: (f64, f64, f64),
    /// Avant de se ranger : les images à laisser passer, le temps que la
    /// fenêtre du trait soit ouverte, pour qu'aucune ne montre un trou.
    prelude: u8,
    dernier: Option<i64>,
    anime: bool,
    /// Pas de transparence en ce moment (voir `Bord::direct`).
    direct: bool,
}

impl Dessin {
    /// Se voit-il quelque chose ? Pendant le prélude, la fenêtre est là, prête,
    /// mais c'est encore le vrai dock qu'on voit.
    fn visible(&self) -> bool {
        self.opacite > 0.0 && self.prelude == 0
    }

    /// La forme du moment dans une fenêtre de l × h : (x, y, largeur, hauteur, rayon).
    fn forme(&self, l: f64, h: f64) -> (f64, f64, f64, f64, f64) {
        // La largeur part devant, la hauteur suit : le trait s'étire puis se lève.
        let el = adoucir(self.p * 1.15);
        let eh = adoucir((self.p - 0.12) / 0.88);
        let w = entre(TRAIT_LARGEUR, self.dock.0, el);
        let hh = entre(TRAIT_EPAISSEUR, self.dock.1, eh);
        let y = h - entre(TRAIT_MARGE, self.marge_dock, eh) - hh;
        ((l - w) / 2.0, y, w, hh, entre(TRAIT_EPAISSEUR / 2.0, RAYON_COINS as f64, eh))
    }
}

/// Une région aux coins arrondis, posée en (x, y).
fn region_arrondie(x: i32, y: i32, l: i32, h: i32, rayon: i32) -> cairo::Region {
    let region = cairo::Region::create();
    for (rx, ry, rl, rh) in rectangles_arrondis(l, h, rayon) {
        let _ = region.union_rectangle(&cairo::RectangleInt::new(x + rx, y + ry, rl, rh));
    }
    region
}

fn dessiner(cr: &cairo::Context, l: f64, h: f64, d: &Dessin) {
    cr.set_operator(cairo::Operator::Source);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
    let _ = cr.paint();
    cr.set_operator(cairo::Operator::Over);
    if !d.visible() {
        return;
    }
    let (x, y, w, hh, rayon) = d.forme(l, h);
    if d.direct {
        // La découpe fait l'arrondi ; derrière elle, aucun pixel ne doit manquer.
        cr.set_source_rgb(d.fond.0, d.fond.1, d.fond.2);
        let _ = cr.paint();
    }
    let contenu = adoucir((d.p - 0.40) / 0.60);

    let g = 1.0 - d.teinte;
    // Un fin contour de l'autre couleur : le trait se lit aussi sur un gris.
    if d.p < 0.5 && !d.direct {
        chemin_arrondi(cr, x - 1.0, y - 1.0, w + 2.0, hh + 2.0, rayon + 1.0);
        cr.set_source_rgba(1.0 - g, 1.0 - g, 1.0 - g, 0.22 * d.opacite * (1.0 - 2.0 * d.p));
        let _ = cr.fill();
    }
    let k = adoucir(d.p * 2.2);
    if d.direct { cr.rectangle(x, y, w, hh) } else { chemin_arrondi(cr, x, y, w, hh, rayon) }
    let _ = cr.save();
    cr.clip();
    // Tout se peint opaque dans un groupe, posé ensuite d'un coup avec la
    // transparence du dock (0,96, comme sa feuille) : deux couches translucides
    // l'une sur l'autre éclaircissaient puis fonçaient le dock en chemin.
    cr.push_group();
    cr.set_source_rgb(entre(g, d.fond.0, k), entre(g, d.fond.1, k), entre(g, d.fond.2, k));
    let _ = cr.paint();
    if let (Some(image), true) = (&d.image, contenu > 0.0) {
        // Le dock grandit avec sa forme, centré dedans.
        let s = entre(0.88, 1.0, adoucir((d.p - 0.12) / 0.88));
        let _ = cr.save();
        cr.translate(x + w / 2.0, y + hh / 2.0);
        cr.scale(s, s);
        if cr.set_source_surface(image, -d.dock.0 / 2.0, -d.dock.1 / 2.0).is_ok() {
            let _ = cr.paint_with_alpha(contenu);
        }
        let _ = cr.restore();
    }
    if cr.pop_group_to_source().is_ok() {
        let _ = cr.paint_with_alpha(if d.direct { 1.0 } else { entre(0.92, 0.96, k) * d.opacite });
    }
    let _ = cr.restore();
}

// ---- L'ensemble ------------------------------------------------------------------

/// Ce que la barre doit dire ou faire pour le repli.
pub struct Barre {
    /// Un menu ou un aperçu du dock est-il ouvert ?
    pub occupe: Box<dyn Fn() -> bool>,
    /// Une application en plein écran couvre-t-elle CET écran ?
    pub plein_ecran: Box<dyn Fn() -> bool>,
    /// Garder la place du dock (vrai) ou la rendre aux fenêtres (faux).
    pub reserver: Box<dyn Fn(bool)>,
}

pub struct Repli {
    panneau: gtk::Window,
    ecran: (i32, i32, i32, i32),
    barre: Barre,
    bord: Bord,
    voile: gtk::Window,
    toile: gtk::DrawingArea,
    logique: RefCell<Logique>,
    dessin: RefCell<Dessin>,
    noir: Cell<Option<bool>>,
    /// Le dock est peint transparent et ne prend plus les clics.
    cache: Cell<bool>,
    clic: Cell<bool>,
    /// Ôter le voile dès que le vrai dock se sera repeint dessous.
    a_lever: Cell<bool>,
    voile_decoupe: Cell<bool>,
    minuteur: RefCell<Option<glib::SourceId>>,
    actif: Cell<bool>,
    tours: Cell<u32>,
    depart: Instant,
}

/// Le réglage : « non » dans ~/.config/grenos/dock-cache garde le dock affiché.
pub fn voulu(reglage: &str) -> bool {
    reglage.trim() != "non"
}

impl Repli {
    /// À appeler une fois le dock affiché.
    pub fn poser(panneau: &gtk::Window, ecran: (i32, i32, i32, i32), barre: Barre) -> Option<Rc<Repli>> {
        let visuel = WidgetExt::screen(panneau)?.rgba_visual()?;
        let bord = Bord::poser(ecran)?;
        // POPUP : openbox ne la gère pas, elle passe par-dessus l'application.
        let voile = gtk::Window::new(gtk::WindowType::Popup);
        voile.set_widget_name("dock-trait");
        voile.set_visual(Some(&visuel));
        voile.set_app_paintable(true);
        // Aucune zone de clic : ce qu'il y a dessous reçoit tout.
        voile.input_shape_combine_region(Some(&cairo::Region::create()));
        let toile = gtk::DrawingArea::new();
        voile.add(&toile);
        toile.show();

        let r = Rc::new(Repli {
            panneau: panneau.clone(),
            ecran,
            barre,
            bord,
            voile,
            toile,
            logique: RefCell::new(Logique::nouvelle()),
            dessin: RefCell::new(Dessin {
                p: 1.0, cible: 1.0, opacite: 0.0, cible_opacite: 0.0, teinte: 0.0, cible_teinte: 0.0,
                image: None, dock: (600.0, 64.0), marge_dock: 8.0, fond: (0.0, 0.0, 0.0),
                prelude: 0, dernier: None, anime: false, direct: false,
            }),
            noir: Cell::new(None),
            cache: Cell::new(false),
            clic: Cell::new(false),
            a_lever: Cell::new(false),
            voile_decoupe: Cell::new(false),
            minuteur: RefCell::new(None),
            actif: Cell::new(false),
            tours: Cell::new(0),
            depart: Instant::now(),
        });

        let faible = Rc::downgrade(&r);
        r.toile.connect_draw(move |z, cr| {
            if let Some(r) = faible.upgrade() {
                dessiner(cr, z.allocated_width() as f64, z.allocated_height() as f64, &r.dessin.borrow());
            }
            glib::Propagation::Stop
        });
        // Rangé, le dock ne peint rien : branché après `natif::arrondir`, ceci
        // passe par-dessus son fond et arrête là, avant les icônes.
        let faible = Rc::downgrade(&r);
        panneau.connect_draw(move |_, cr| {
            let Some(r) = faible.upgrade() else { return glib::Propagation::Proceed };
            if !r.cache.get() {
                if r.a_lever.take() {
                    r.lever_le_voile();
                }
                return glib::Propagation::Proceed;
            }
            cr.set_operator(cairo::Operator::Source);
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
            let _ = cr.paint();
            glib::Propagation::Stop
        });
        // Une application s'ouvre, le dock s'élargit : `natif::arrondir` vient de
        // lui rendre sa forme entière. Rangé, il redeviendrait un rectangle noir.
        let faible = Rc::downgrade(&r);
        panneau.connect_size_allocate(move |_, _| {
            if let Some(r) = faible.upgrade() {
                r.former_le_dock();
            }
        });
        let faible = Rc::downgrade(&r);
        use std::os::unix::io::AsRawFd;
        glib::source::unix_fd_add_local(r.bord.conn.stream().as_raw_fd(), glib::IOCondition::IN, move |_, _| {
            let Some(r) = faible.upgrade() else { return glib::ControlFlow::Break };
            r.ecouter();
            glib::ControlFlow::Continue
        });
        // picom arrive après la barre, ou s'arrête : on suit.
        if let Some(e) = WidgetExt::screen(panneau) {
            let faible = Rc::downgrade(&r);
            e.connect_composited_changed(move |_| {
                if let Some(r) = faible.upgrade() {
                    r.verifier();
                }
            });
        }
        r.verifier();
        Some(r)
    }

    pub fn actif(&self) -> bool {
        self.actif.get()
    }

    /// Le dock peut-il se cacher, maintenant ? (compositeur et réglage)
    pub fn verifier(self: &Rc<Self>) {
        let compose = WidgetExt::screen(&self.panneau).is_some_and(|e| e.is_composited());
        let actif = compose && voulu(&theme::reglage("dock-cache"));
        if actif == self.actif.get() {
            return;
        }
        self.actif.set(actif);
        *self.logique.borrow_mut() = Logique::nouvelle();
        (self.barre.reserver)(!actif);
        if actif {
            dire("dock : il se cache tout seul");
            self.bord.ecouter_les_clics(true);
            self.bord.fond_transparent(&self.panneau);
            // picom démarre peut-être à peine : on lui laisse le temps d'ouvrir
            // sa fenêtre avant de la regarder.
            let faible = Rc::downgrade(self);
            glib::timeout_add_local_once(Duration::from_millis(1500), move || {
                if let Some(r) = faible.upgrade().filter(|r| r.actif.get()) {
                    r.suivre_la_transparence();
                }
            });
            self.programmer();
        } else {
            dire("dock : il reste affiche");
            if let Some(id) = self.minuteur.borrow_mut().take() {
                id.remove();
            }
            self.bord.effacer();
            self.bord.ecouter_les_clics(false);
            {
                let mut d = self.dessin.borrow_mut();
                d.p = 1.0;
                d.cible = 1.0;
                d.opacite = 0.0;
                d.cible_opacite = 0.0;
                d.prelude = 0;
                d.direct = false;
            }
            self.replier(false);
            self.ranger_le_voile();
        }
    }

    /// Le menu s'ouvre : le dock vient avec lui.
    pub fn sortir(self: &Rc<Self>) {
        if self.actif.get() {
            let ordre = self.logique.borrow_mut().sortir();
            self.executer(ordre);
        }
    }

    fn maintenant(&self) -> u64 {
        self.depart.elapsed().as_millis() as u64
    }

    fn bas(&self) -> i32 {
        self.ecran.1 + self.ecran.3
    }

    fn ecouter(self: &Rc<Self>) {
        let (touchee, clic, transparence) = self.bord.evenements();
        if !self.actif.get() {
            return;
        }
        if transparence {
            self.suivre_la_transparence();
        }
        if clic {
            self.clic.set(true);
            // Tout de suite : au prochain regard, la souris serait ailleurs.
            if let Some(id) = self.minuteur.borrow_mut().take() {
                id.remove();
            }
            self.regarder();
        }
        if touchee {
            let plein = (self.barre.plein_ecran)();
            if plein {
                dire("dock : un plein ecran devant, il reste range");
            }
            let ordre = self.logique.borrow_mut().toucher(self.maintenant(), plein);
            if self.logique.borrow().phase != Phase::Range {
                self.bord.effacer();
                self.bord.ecouter_les_clics(true);
            }
            self.executer(ordre);
        }
    }

    fn voir(&self) -> Option<Regard> {
        let (x, y, bouton) = self.bord.souris()?;
        let (ox, oy, l, h) = self.ecran;
        let ici = x >= ox && x < ox + l && y >= oy && y < oy + h;
        let (px, py) = self.panneau.position();
        let (pl, _) = self.panneau.size();
        let au_bord = ici && y >= self.bas() - ZONE_BORD;
        Some(Regard {
            au_bord,
            sur_trait: au_bord && (x - ox - l / 2).abs() <= TRAIT_LARGEUR as i32 / 2 + 30,
            // Un peu d'air autour : frôler le bord du dock n'est pas le quitter.
            sur_dock: ici && x >= px - 10 && x < px + pl + 10 && y >= py - 12,
            bouton,
            clic: self.clic.take(),
            occupe: (self.barre.occupe)(),
        })
    }

    fn regarder(self: &Rc<Self>) {
        if !self.actif.get() {
            return;
        }
        if let Some(r) = self.voir() {
            let ordre = self.logique.borrow_mut().regarder(self.maintenant(), r);
            if ordre == Ordre::Rien && self.logique.borrow().phase == Phase::Trait {
                // Le fond change sous le trait (on fait défiler une page).
                self.tours.set(self.tours.get().wrapping_add(1));
                if self.tours.get() % 8 == 0 {
                    self.lire_fond();
                }
            }
            self.executer(ordre);
        }
        self.programmer();
        // Une réponse lue ci-dessus a pu faire entrer un événement dans le
        // tampon de x11rb : la prise ne se réveillerait pas pour lui.
        self.ecouter();
    }

    fn programmer(self: &Rc<Self>) {
        if let Some(id) = self.minuteur.borrow_mut().take() {
            id.remove();
        }
        if !self.actif.get() {
            return;
        }
        let Some(ms) = self.logique.borrow().periode() else { return };
        let faible = Rc::downgrade(self);
        *self.minuteur.borrow_mut() = Some(glib::timeout_add_local_once(Duration::from_millis(ms), move || {
            if let Some(r) = faible.upgrade() {
                r.minuteur.borrow_mut().take();
                r.regarder();
            }
        }));
    }

    fn executer(self: &Rc<Self>, ordre: Ordre) {
        if ordre != Ordre::Rien {
            self.suivre_la_transparence();
        }
        match ordre {
            Ordre::Rien => return,
            Ordre::TendreLaBande => {
                self.bord.ecouter_les_clics(false);
                self.bord.tendre();
            }
            Ordre::MontrerTrait => {
                self.placer();
                self.lire_fond();
                {
                    let mut d = self.dessin.borrow_mut();
                    d.p = 0.0;
                    d.cible = 0.0;
                    d.cible_opacite = 1.0;
                    if d.opacite <= 0.0 {
                        d.teinte = d.cible_teinte;
                    }
                }
                self.montrer_le_voile();
                self.animer();
            }
            Ordre::EffacerTrait => {
                self.dessin.borrow_mut().cible_opacite = 0.0;
                self.animer();
            }
            Ordre::Sortir => {
                self.placer();
                self.photographier();
                self.bord.effacer();
                self.bord.ecouter_les_clics(true);
                {
                    let mut d = self.dessin.borrow_mut();
                    // Rangeait-il à peine, dock encore dessous ? Rien à rejouer.
                    d.prelude = 0;
                    d.cible = 1.0;
                    d.opacite = 1.0;
                    d.cible_opacite = 1.0;
                }
                self.montrer_le_voile();
                self.animer();
                dire("dock : sorti");
            }
            Ordre::Rentrer => {
                dire("dock : range");
                if (self.barre.plein_ecran)() {
                    // Un jeu a pris l'écran entre-temps : rien par-dessus lui.
                    let mut d = self.dessin.borrow_mut();
                    d.p = 0.0;
                    d.cible = 0.0;
                    d.opacite = 0.0;
                    d.cible_opacite = 0.0;
                    drop(d);
                    self.ranger_le_voile();
                    self.replier(true);
                } else {
                    self.placer();
                    self.lire_fond();
                    let entier = !self.cache.get();
                    if entier {
                        self.photographier();
                    }
                    {
                        let mut d = self.dessin.borrow_mut();
                        if entier {
                            d.p = 1.0;
                            d.prelude = 3;
                            d.teinte = d.cible_teinte;
                        }
                        d.cible = 0.0;
                        d.opacite = 1.0;
                        d.cible_opacite = 1.0;
                    }
                    self.montrer_le_voile();
                    self.animer();
                }
            }
        }
        self.programmer();
    }

    /// Le voile couvre la place du dock, jusqu'au bas de l'écran.
    fn placer(&self) {
        let (pl, ph) = self.panneau.size();
        let (_, py) = self.panneau.position();
        let l = pl.max(TRAIT_LARGEUR as i32 + 4);
        let h = (self.bas() - py).max(ph);
        {
            let mut d = self.dessin.borrow_mut();
            d.dock = (pl as f64, ph as f64);
            d.marge_dock = (h - ph) as f64;
            d.fond = theme::palette().get("fond").and_then(|c| theme::rgb(c)).unwrap_or((0.03, 0.03, 0.05));
        }
        self.toile.set_size_request(l, h);
        self.voile.resize(l, h);
        self.voile.move_(self.ecran.0 + ((self.ecran.2 - l) / 2).max(0), self.bas() - h);
    }

    /// Le dock tel qu'il est, dans une image que l'animation étire.
    fn photographier(&self) {
        let (l, h) = self.panneau.size();
        let e = self.panneau.scale_factor();
        let image = cairo::ImageSurface::create(cairo::Format::ARgb32, l * e, h * e).ok();
        if let Some(image) = &image {
            image.set_device_scale(e as f64, e as f64);
            if let Ok(cr) = cairo::Context::new(image) {
                let cache = self.cache.replace(false);
                self.panneau.draw(&cr);
                self.cache.set(cache);
            }
        }
        self.dessin.borrow_mut().image = image;
    }

    fn lire_fond(self: &Rc<Self>) {
        let l = TRAIT_LARGEUR as i32;
        let x = self.ecran.0 + (self.ecran.2 - l) / 2;
        let Some(c) = self.bord.clarte(x, self.bas() - LIGNES_LUES, l, LIGNES_LUES) else { return };
        let noir = trait_noir(c, self.noir.get());
        self.noir.set(Some(noir));
        let cible = if noir { 1.0 } else { 0.0 };
        let change = {
            let mut d = self.dessin.borrow_mut();
            let change = d.cible_teinte != cible;
            d.cible_teinte = cible;
            change
        };
        if change && self.voile.is_visible() {
            self.animer();
        }
    }

    /// Cacher le dock SANS le fermer : sa fenêtre reste ouverte, transparente.
    /// Openbox n'a donc rien à replacer, et il revient à l'image près.
    fn replier(&self, oui: bool) {
        self.cache.set(oui);
        let rien = cairo::Region::create();
        self.panneau.input_shape_combine_region(if oui { Some(&rien) } else { None });
        self.former_le_dock();
        self.panneau.queue_draw();
    }

    /// La découpe du dock, sans transparence seulement : arrondi s'il est sorti
    /// (ses coins étaient noirs), plus de forme du tout s'il est rangé.
    ///
    /// Quand picom peint, on n'y touche JAMAIS : changer la forme d'une fenêtre
    /// pendant l'animation lui faisait garder l'ancienne image à l'écran, puis
    /// montrer un rectangle noir (vu image par image, 25 décembre).
    fn former_le_dock(&self) {
        if !self.actif.get() {
            return crate::decouper_maintenant(&self.panneau);
        }
        let Some(cadre) = self.panneau.window() else { return };
        let region = self.dessin.borrow().direct.then(|| {
            if self.cache.get() {
                return cairo::Region::create();
            }
            let (l, h) = self.panneau.size();
            region_arrondie(0, 0, l, h, RAYON_COINS)
        });
        cadre.shape_combine_region(region.as_ref(), 0, 0);
    }

    /// La découpe du trait et de l'animation, sans transparence seulement.
    fn former_le_voile(&self) {
        let Some(cadre) = self.voile.window() else { return };
        let d = self.dessin.borrow();
        if !d.direct {
            if self.voile_decoupe.get() {
                cadre.shape_combine_region(None, 0, 0);
            }
            return;
        }
        self.voile_decoupe.set(true);
        let region = if d.visible() {
            let (l, h) = self.voile.size();
            let (x, y, w, hh, r) = d.forme(l as f64, h as f64);
            region_arrondie(x.round() as i32, y.round() as i32, w.round() as i32, hh.round() as i32, r as i32)
        } else {
            cairo::Region::create()
        };
        cadre.shape_combine_region(Some(&region), 0, 0);
    }

    /// Relit si la transparence marche en ce moment, et découpe en conséquence.
    fn suivre_la_transparence(&self) {
        let direct = self.bord.direct();
        if std::mem::replace(&mut self.dessin.borrow_mut().direct, direct) == direct {
            return;
        }
        dire(if direct { "dock : un jeu coupe la transparence, on decoupe" } else { "dock : la transparence est revenue" });
        self.former_le_dock();
        self.former_le_voile();
        self.panneau.queue_draw();
        self.toile.queue_draw();
    }

    fn ranger_le_voile(&self) {
        self.voile.hide();
        // Découpée, elle ne resservira pas : picom retient la découpe d'une
        // fenêtre fermée, et l'animation suivante se jouait dedans, invisible.
        if self.voile_decoupe.take() {
            self.voile.unrealize();
        }
    }

    fn montrer_le_voile(&self) {
        // Découpé avant d'être ouvert : sinon, un rectangle noir d'une image.
        if !self.voile.is_realized() {
            self.voile.realize();
            self.bord.fond_transparent(&self.voile);
        }
        self.former_le_voile();
        self.voile.show();
    }

    fn animer(self: &Rc<Self>) {
        {
            let mut d = self.dessin.borrow_mut();
            if !self.voile.is_visible() {
                // Rien à l'écran : GTK n'appellerait jamais la suite.
                d.opacite = d.cible_opacite;
                d.teinte = d.cible_teinte;
                return;
            }
            if d.anime {
                return;
            }
            d.anime = true;
            d.dernier = None;
        }
        let faible = Rc::downgrade(self);
        self.toile.add_tick_callback(move |toile, horloge| {
            let Some(r) = faible.upgrade() else { return glib::ControlFlow::Break };
            toile.queue_draw();
            let suite = r.image_suivante(horloge.frame_time());
            r.former_le_voile();
            suite
        });
    }

    fn image_suivante(self: &Rc<Self>, t: i64) -> glib::ControlFlow {
        let mut d = self.dessin.borrow_mut();
        let dt = d.dernier.map(|a| ((t - a) as f64 / 1e6).clamp(0.0, 0.05)).unwrap_or(0.0);
        d.dernier = Some(t);
        if d.prelude > 0 {
            d.prelude -= 1;
            if d.prelude == 0 {
                drop(d);
                self.replier(true);
            }
            return glib::ControlFlow::Continue;
        }
        d.p = avancer(d.p, d.cible, dt / DUREE_MORPHOSE);
        d.opacite = avancer(d.opacite, d.cible_opacite, dt / DUREE_FONDU);
        d.teinte = avancer(d.teinte, d.cible_teinte, dt / DUREE_TEINTE);
        if d.p != d.cible || d.opacite != d.cible_opacite || d.teinte != d.cible_teinte {
            return glib::ControlFlow::Continue;
        }
        d.anime = false;
        let (ouvert, efface) = (d.p >= 1.0, d.opacite <= 0.0);
        if efface {
            d.image = None;
        }
        drop(d);
        if efface {
            self.ranger_le_voile();
        } else if ouvert {
            // Le vrai dock revient DESSOUS ; le voile, identique, s'en va une
            // fois qu'il s'est repeint.
            self.a_lever.set(true);
            self.replier(false);
        }
        glib::ControlFlow::Break
    }

    /// 12 ms : l'image que le dock est en train de peindre part à l'écran.
    fn lever_le_voile(self: &Rc<Self>) {
        let faible = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(12), move || {
            let Some(r) = faible.upgrade() else { return };
            let mut d = r.dessin.borrow_mut();
            if d.cible >= 1.0 && d.p >= 1.0 {
                d.opacite = 0.0;
                d.cible_opacite = 0.0;
                d.image = None;
                drop(d);
                r.ranger_le_voile();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOIN: Regard = Regard { au_bord: false, sur_trait: false, sur_dock: false, bouton: false, clic: false, occupe: false };
    const BORD: Regard = Regard { au_bord: true, ..LOIN };
    const TRAIT: Regard = Regard { au_bord: true, sur_trait: true, ..LOIN };
    const DOCK: Regard = Regard { sur_dock: true, ..LOIN };

    fn tenu(r: Regard) -> Regard {
        Regard { bouton: true, ..r }
    }

    fn rangee() -> Logique {
        let mut l = Logique::nouvelle();
        l.phase = Phase::Range;
        l
    }

    #[test]
    fn trois_secondes_dehors_et_le_dock_se_range() {
        let mut l = Logique::nouvelle();
        assert_eq!(l.regarder(0, DOCK), Ordre::Rien);
        assert_eq!(l.regarder(10_000, DOCK), Ordre::Rien, "la souris dessus : il reste");
        assert_eq!(l.regarder(10_040, LOIN), Ordre::Rien);
        assert_eq!(l.regarder(13_000, LOIN), Ordre::Rien);
        assert_eq!(l.regarder(13_040, LOIN), Ordre::Rentrer);
        assert_eq!(l.phase, Phase::Trait);
    }

    #[test]
    fn revenir_dessus_remet_le_compte_a_zero() {
        let mut l = Logique::nouvelle();
        l.regarder(0, LOIN);
        l.regarder(2_900, DOCK);
        assert_eq!(l.regarder(3_100, LOIN), Ordre::Rien);
        assert_eq!(l.regarder(6_000, LOIN), Ordre::Rien);
        assert_eq!(l.regarder(6_100, LOIN), Ordre::Rentrer);
    }

    #[test]
    fn un_menu_ouvert_garde_le_dock() {
        let mut l = Logique::nouvelle();
        let menu = Regard { occupe: true, ..LOIN };
        l.regarder(0, menu);
        assert_eq!(l.regarder(60_000, tenu(menu)), Ordre::Rien);
        assert_eq!(l.regarder(60_040, menu), Ordre::Rien, "un clic dans le menu ne le range pas");
    }

    #[test]
    fn un_clic_dans_l_application_range_le_dock_tout_de_suite() {
        let mut l = Logique::nouvelle();
        l.regarder(0, LOIN);
        assert_eq!(l.regarder(200, tenu(LOIN)), Ordre::Rien);
        assert_eq!(l.regarder(240, LOIN), Ordre::Rentrer);
    }

    #[test]
    fn le_trait_puis_le_dock() {
        let mut l = rangee();
        assert_eq!(l.toucher(0, false), Ordre::MontrerTrait);
        assert_eq!(l.regarder(40, TRAIT), Ordre::Rien);
        assert_eq!(l.regarder(120, TRAIT), Ordre::Rien, "un simple passage ne l'ouvre pas");
        assert_eq!(l.regarder(200, TRAIT), Ordre::Sortir);
        assert_eq!(l.phase, Phase::Sorti);
    }

    #[test]
    fn a_cote_du_trait_il_se_montre_puis_s_efface() {
        let mut l = rangee();
        l.toucher(0, false);
        assert_eq!(l.regarder(1_000, BORD), Ordre::Rien);
        assert_eq!(l.regarder(1_800, BORD), Ordre::EffacerTrait);
        // La souris est toujours au bord : la bande lui reviendrait dessous.
        assert_eq!(l.regarder(2_000, BORD), Ordre::Rien);
        // Elle glisse jusqu'à sa place : il revient.
        assert_eq!(l.regarder(2_200, TRAIT), Ordre::MontrerTrait);
        assert_eq!(l.regarder(2_400, TRAIT), Ordre::Sortir);
    }

    #[test]
    fn quitter_le_bord_retend_la_bande_et_plus_rien_ne_tourne() {
        let mut l = rangee();
        l.toucher(0, false);
        assert_eq!(l.regarder(1_900, LOIN), Ordre::EffacerTrait);
        assert_eq!(l.regarder(2_100, LOIN), Ordre::TendreLaBande);
        assert_eq!(l.phase, Phase::Range);
        assert_eq!(l.periode(), None);
    }

    #[test]
    fn cliquer_un_bouton_du_bas_n_ouvre_pas_le_dock() {
        let mut l = rangee();
        l.toucher(0, false);
        l.regarder(40, TRAIT);
        assert_eq!(l.regarder(80, tenu(TRAIT)), Ordre::Rien);
        assert_eq!(l.regarder(160, TRAIT), Ordre::EffacerTrait);
        // La souris reste sur le bouton : toujours pas de dock.
        assert_eq!(l.regarder(5_000, TRAIT), Ordre::Rien);
        // Repartie : on recommence normalement.
        assert_eq!(l.regarder(5_200, LOIN), Ordre::TendreLaBande);
        assert_eq!(l.toucher(6_000, false), Ordre::MontrerTrait);
    }

    #[test]
    fn un_clic_trop_bref_pour_etre_vu_tenu_compte_aussi() {
        let mut l = rangee();
        l.toucher(0, false);
        assert_eq!(l.regarder(40, Regard { clic: true, ..TRAIT }), Ordre::EffacerTrait);
        let mut l = Logique::nouvelle();
        l.regarder(0, LOIN);
        assert_eq!(l.regarder(40, Regard { clic: true, ..LOIN }), Ordre::Rentrer);
        // Sur le dock lui-même, un clic ne le range pas.
        let mut l = Logique::nouvelle();
        assert_eq!(l.regarder(40, Regard { clic: true, ..DOCK }), Ordre::Rien);
        assert_eq!(l.regarder(80, LOIN), Ordre::Rien);
    }

    #[test]
    fn apporter_une_application_au_dock_l_ouvre() {
        let mut l = rangee();
        l.toucher(0, false);
        l.regarder(40, tenu(TRAIT));
        assert_eq!(l.regarder(300, tenu(TRAIT)), Ordre::Rien);
        assert_eq!(l.regarder(740, tenu(TRAIT)), Ordre::Sortir);
    }

    #[test]
    fn rien_par_dessus_un_jeu_en_plein_ecran() {
        let mut l = rangee();
        assert_eq!(l.toucher(0, true), Ordre::Rien);
        assert_eq!(l.regarder(5_000, TRAIT), Ordre::Rien);
        assert_eq!(l.regarder(5_200, LOIN), Ordre::TendreLaBande);
    }

    #[test]
    fn la_touche_windows_fait_sortir_le_dock() {
        let mut l = rangee();
        assert_eq!(l.sortir(), Ordre::Sortir);
        assert_eq!(l.sortir(), Ordre::Rien);
    }

    #[test]
    fn trait_blanc_sur_noir_et_noir_sur_blanc() {
        let uni = |v: u8| clarte(&[v, v, v, 0].repeat(50)).unwrap();
        assert!(!trait_noir(uni(0), None));
        assert!(trait_noir(uni(255), None));
        assert!(clarte(&[]).is_none());
        // Un gris moyen ne le fait pas clignoter.
        assert!(trait_noir(0.55, Some(true)) && !trait_noir(0.55, Some(false)));
    }

    #[test]
    fn le_reglage_le_garde_affiche() {
        assert!(voulu("") && voulu("oui\n") && !voulu("non\n"));
    }
}
