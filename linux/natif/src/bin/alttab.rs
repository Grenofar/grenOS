//! grenos-alt-tab : changer de fenêtre en voyant ce qu'on choisit
//! (10 décembre). Grenofar : « améliore Alt+Tab, en termes de design : qu'on
//! voie le nom de la page, le logo et un aperçu de la fenêtre ».
//!
//! Avant, c'était la liste d'openbox (NextWindow) : une ligne de texte par
//! fenêtre. Maintenant une carte par fenêtre, la plus récemment utilisée
//! d'abord : l'icône de l'application et le titre de la fenêtre en haut,
//! l'aperçu de son contenu dessous (sa grande icône quand elle est réduite :
//! une fenêtre réduite n'a rien à montrer).
//!
//! Lancé par openbox (rc.xml) à Alt+Tab, et `--precedent` à Alt+Maj+Tab. Il
//! prend le clavier : Tab avance, Maj+Tab recule, les flèches aussi ; lâcher
//! Alt (ou Entrée, ou un clic sur une carte) montre la fenêtre choisie ;
//! Échap ne change rien. Un Alt+Tab bref, Alt lâché avant que la liste ne
//! s'affiche, passe directement à la fenêtre d'avant, comme sous Windows.
//!
//! PLUS GRAND, ET CHAQUE FENÊTRE A SON IMAGE (10 décembre, Grenofar :
//! « agrandis et améliore le design de alt+tab », « on peut pas voir l'aperçu
//! de Steam et War Robots »). Les cartes prennent la place de l'écran (jusqu'à
//! 360 px d'aperçu), l'aperçu a ses coins arrondis et garde ses proportions,
//! le titre COMPLET de la fenêtre choisie s'écrit au-dessus de la rangée. Une
//! fenêtre réduite montre sa dernière image gardée (natif::apercus), un peu
//! éteinte, avec « Réduite » dessus — plus seulement son icône.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::gdk_pixbuf::{Colorspace, InterpType, Pixbuf};
use gtk::prelude::*;
use gtk::{gdk, glib};
use natif::fenetres::{Ecran, Fenetre};
use natif::{classe, dire};

/// L'aperçu : entre ces deux largeurs, selon la place (voir `largeur_apercu`).
const APERCU_MIN: i32 = 220;
const APERCU_MAX: i32 = 360;
/// Ce qu'une carte ajoute autour de son aperçu (marges, bord, rembourrage).
const AUTOUR_CARTE: i32 = 2 * 10 + 8;

const STYLE: &str = r#"
#alttab { background-color: alpha(@fond, 0.93); border: 1px solid alpha(@texte, 0.10); border-radius: 14px; }
.alttab-entete { color: alpha(@texte, 0.92); font-size: 15px; font-weight: 600; margin: 4px 28px 8px 28px; }
.alttab-carte {
    border-radius: 16px;
    background-color: transparent; border: none;
    transition: background-color 120ms ease, box-shadow 120ms ease;
}
.alttab-carte:hover { background-color: alpha(@texte, 0.05); }
.alttab-choisie, .alttab-choisie:hover {
    background-color: alpha(@accent, 0.16);
    box-shadow: inset 0 0 0 2px @accent;
}
.alttab-titre { color: alpha(@texte, 0.72); font-size: 13px; }
.alttab-choisie .alttab-titre { color: @texte; font-weight: 600; }
.alttab-vide { color: @texte-faible; font-size: 15px; padding: 24px 40px; }
"#;

/// La largeur d'un aperçu pour `n` cartes sur un écran de `largeur_ecran` :
/// la rangée prend au plus 90 % de l'écran, chaque aperçu entre 220 et 360.
/// Au-delà de ce qui tient au minimum, la rangée défile.
pub fn largeur_apercu(n: usize, largeur_ecran: i32) -> i32 {
    let n = n.max(1) as i32;
    let dispo = largeur_ecran * 9 / 10 - 40;
    (dispo / n - AUTOUR_CARTE).clamp(APERCU_MIN, APERCU_MAX)
}

/// L'ordre de Windows : la fenêtre au premier plan d'abord, puis les autres
/// de la plus récemment utilisée à la plus ancienne (l'empilement d'openbox,
/// du haut vers le bas) ; les réduites ensuite, dans le même ordre.
pub fn ordonner(fenetres: Vec<Fenetre>, empilement: &[u32], active: Option<u32>) -> Vec<Fenetre> {
    let rang = |f: &Fenetre| {
        let haut = empilement.iter().rev().position(|x| *x == f.xid).unwrap_or(usize::MAX - 1);
        (Some(f.xid) != active, f.reduite, haut)
    };
    let mut v = fenetres;
    v.sort_by_key(rang);
    v
}

/// La carte choisie au départ : la fenêtre d'AVANT (la deuxième), ou la
/// dernière avec `--precedent`.
pub fn depart(n: usize, precedent: bool) -> usize {
    match (n, precedent) {
        (0 | 1, _) => 0,
        (n, true) => n - 1,
        _ => 1,
    }
}

fn pixbuf(rgba: Vec<u8>, l: u32, h: u32) -> Pixbuf {
    Pixbuf::from_bytes(&glib::Bytes::from_owned(rgba), Colorspace::Rgb, true, 8, l as i32, h as i32, (l * 4) as i32)
}

/// Un rectangle aux coins arrondis, en chemin cairo.
fn chemin_arrondi(cr: &gtk::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    use std::f64::consts::PI;
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

/// L'icône de la fenêtre, à la taille voulue (la sienne, sinon celle du thème).
fn icone_de(ecran: &Ecran, f: &Fenetre, taille: i32) -> Option<Pixbuf> {
    ecran.icone(f.xid, (taille * 2) as u32)
        .map(|(rgba, l, h)| pixbuf(rgba, l, h))
        .or_else(|| natif::pixbuf_de(&[&f.classe.to_lowercase(), "application-x-executable"], taille))
        .and_then(|p| p.scale_simple(taille, taille, InterpType::Bilinear))
}

/// L'aperçu : l'image de la fenêtre REMPLIT le cadre (centrée, rognée au
/// besoin, jamais déformée), coins arrondis, et l'icône de l'application en
/// pastille dans l'angle — on reconnaît l'application d'un coup d'œil, comme
/// sur un Mac. Réduite : sa dernière image gardée, un peu éteinte, avec
/// « Réduite ». Rien à montrer : un fond doux et sa grande icône au milieu.
fn image_apercu(ecran: &Ecran, f: &Fenetre, largeur: i32, hauteur: i32) -> gtk::Widget {
    let image = ecran.apercu_ou_dernier(f.xid, f.reduite).map(|(rgba, l, h)| pixbuf(rgba, l, h));
    let grande = if image.is_none() { icone_de(ecran, f, 80) } else { None };
    let pastille = if image.is_some() { icone_de(ecran, f, 30) } else { None };
    let reduite = f.reduite;
    let zone = gtk::DrawingArea::new();
    zone.set_size_request(largeur, hauteur);
    zone.connect_draw(move |z, cr| {
        let (w, h) = (z.allocated_width() as f64, z.allocated_height() as f64);
        cr.save().ok();
        chemin_arrondi(cr, 0.0, 0.0, w, h, 10.0);
        cr.clip();
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.05);
        let _ = cr.paint();
        if let Some(pb) = &image {
            let (pw, ph) = (pb.width() as f64, pb.height() as f64);
            let echelle = (w / pw).max(h / ph);
            let (sw, sh) = ((pw * echelle).ceil().max(1.0), (ph * echelle).ceil().max(1.0));
            if let Some(petite) = pb.scale_simple(sw as i32, sh as i32, InterpType::Bilinear) {
                // Le haut de la fenêtre compte plus que le bas : on rogne en bas.
                cr.set_source_pixbuf(&petite, ((w - sw) / 2.0).round(), 0.0);
                let _ = cr.paint_with_alpha(if reduite { 0.5 } else { 1.0 });
            }
        } else if let Some(ic) = &grande {
            let (iw, ih) = (ic.width() as f64, ic.height() as f64);
            cr.set_source_pixbuf(ic, ((w - iw) / 2.0).round(), ((h - ih) / 2.0).round());
            let _ = cr.paint();
        }
        // Un liseré très fin : l'image se détache d'un fond de même couleur.
        chemin_arrondi(cr, 0.5, 0.5, w - 1.0, h - 1.0, 10.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        cr.restore().ok();
        if let Some(ic) = &pastille {
            // La pastille : un carré sombre arrondi, l'icône dedans.
            let (c, m) = (42.0, 8.0);
            let (x, y) = (m, h - c - m);
            chemin_arrondi(cr, x, y, c, c, 10.0);
            cr.set_source_rgba(0.06, 0.07, 0.10, 0.82);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
            let (iw, ih) = (ic.width() as f64, ic.height() as f64);
            cr.set_source_pixbuf(ic, (x + (c - iw) / 2.0).round(), (y + (c - ih) / 2.0).round());
            let _ = cr.paint();
            if reduite {
                let texte = "Réduite";
                cr.select_font_face("Sans", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Bold);
                cr.set_font_size(11.0);
                let large = cr.text_extents(texte).map(|e| e.x_advance()).unwrap_or(44.0);
                let (bx, by) = (x + c + 6.0, y + (c - 20.0) / 2.0);
                chemin_arrondi(cr, bx, by, large + 16.0, 20.0, 10.0);
                cr.set_source_rgba(0.06, 0.07, 0.10, 0.82);
                let _ = cr.fill();
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.9);
                cr.move_to(bx + 8.0, by + 14.0);
                let _ = cr.show_text(texte);
            }
        }
        glib::Propagation::Stop
    });
    zone.upcast()
}

struct Selecteur {
    ecran: Ecran,
    fenetre: gtk::Window,
    /// Le titre complet de la fenêtre choisie, au-dessus de la rangée.
    entete: gtk::Label,
    cartes: RefCell<Vec<(gtk::EventBox, u32, String)>>,
    choisie: Cell<usize>,
    fini: Cell<bool>,
}

impl Selecteur {
    fn choisir(&self, i: usize) {
        let cartes = self.cartes.borrow();
        if cartes.is_empty() {
            return;
        }
        let i = i % cartes.len();
        for (j, (c, _, _)) in cartes.iter().enumerate() {
            let s = c.style_context();
            if j == i { s.add_class("alttab-choisie") } else { s.remove_class("alttab-choisie") }
        }
        self.entete.set_text(&cartes[i].2);
        // La rangée défile : la carte choisie reste en vue.
        let carte = cartes[i].0.clone();
        if let Some(defile) = carte.ancestor(gtk::ScrolledWindow::static_type()).and_then(|w| w.downcast::<gtk::ScrolledWindow>().ok()) {
            let a = carte.allocation();
            let h = defile.hadjustment();
            if (a.x() as f64) < h.value() {
                h.set_value(a.x() as f64);
            } else if (a.x() + a.width()) as f64 > h.value() + h.page_size() {
                h.set_value((a.x() + a.width()) as f64 - h.page_size());
            }
        }
        self.choisie.set(i);
    }

    fn avancer(&self, pas: isize) {
        let n = self.cartes.borrow().len() as isize;
        if n > 0 {
            self.choisir(((self.choisie.get() as isize + pas).rem_euclid(n)) as usize);
        }
    }

    /// Montre la fenêtre choisie, et s'en va.
    fn valider(&self) {
        if self.fini.replace(true) {
            return;
        }
        let xid = self.cartes.borrow().get(self.choisie.get()).map(|(_, x, _)| *x);
        self.fenetre.hide();
        if let Some(x) = xid {
            self.ecran.activer(x, gtk::current_event_time());
        }
        // Le temps qu'openbox reçoive la demande.
        glib::timeout_add_local_once(Duration::from_millis(60), gtk::main_quit);
    }

    fn annuler(&self) {
        if !self.fini.replace(true) {
            gtk::main_quit();
        }
    }
}

fn alt_tenu() -> bool {
    gdk::Display::default().and_then(|d| gdk::Keymap::for_display(&d)).is_some_and(|k| k.modifier_state() & gdk::ModifierType::MOD1_MASK.bits() != 0)
}

fn main() {
    let precedent = std::env::args().any(|a| a == "--precedent");
    // `--apercu` : montrer la liste 8 s, sans prendre le clavier ni changer
    // de fenêtre (pour la regarder, ou la photographier en CI).
    let apercu = std::env::args().any(|a| a == "--apercu");
    // UN SEUL SÉLECTEUR. Un second Tab tapé avant que la liste ait pris le
    // clavier arrive à openbox, qui relance ce programme : il fait alors
    // avancer (ou reculer) celui qui est déjà ouvert, et s'en va.
    let carnet = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/tmp")).join("grenos-alt-tab.pid");
    if !apercu {
        if let Some(pid) = std::fs::read_to_string(&carnet).ok().and_then(|t| t.trim().parse::<i32>().ok()) {
            // SAFETY: kill avec le signal 0 ne fait que vérifier ; puis un signal à un pid à nous.
            if pid > 0 && unsafe { libc::kill(pid, 0) } == 0
                && std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim() == "grenos-alt-tab") {
                unsafe { libc::kill(pid, if precedent { natif::SIGUSR2 } else { natif::SIGUSR1 }) };
                return;
            }
        }
        let _ = std::fs::write(&carnet, std::process::id().to_string());
    }
    if gtk::init().is_err() {
        eprintln!("grenos-alt-tab : pas d'écran X");
        std::process::exit(1);
    }
    let Some(ecran) = Ecran::ouvrir() else {
        eprintln!("grenos-alt-tab : pas d'écran X");
        std::process::exit(1);
    };
    let fenetres = ordonner(ecran.fenetres(), &ecran.empilement(), ecran.active());
    // Alt déjà lâché (un Alt+Tab bref) : directement la fenêtre d'avant.
    if !apercu && !alt_tenu() && fenetres.len() > 1 {
        let i = depart(fenetres.len(), precedent);
        ecran.activer(fenetres[i].xid, gtk::current_event_time());
        std::thread::sleep(Duration::from_millis(60));
        return;
    }
    let _style = natif::Style::poser(STYLE);

    let f = gtk::Window::new(gtk::WindowType::Popup);
    f.set_widget_name("alttab");
    f.set_type_hint(gdk::WindowTypeHint::Utility);
    // Au milieu de l'écran où est le pointeur (deux écrans : pas à cheval).
    let moniteur = gdk::Display::default().and_then(|d| {
        let p = d.default_seat()?.pointer()?;
        let (_, x, y) = p.position();
        d.monitor_at_point(x, y).or_else(|| d.primary_monitor())
    }).map(|m| m.geometry());
    if let Some(g) = moniteur {
        f.connect_size_allocate(move |w, _| {
            let (l, h) = w.size();
            let voulu = (g.x() + (g.width() - l) / 2, g.y() + (g.height() - h) / 2);
            if w.position() != voulu {
                w.move_(voulu.0, voulu.1);
            }
        });
    }
    natif::arrondir(&f);
    let corps = gtk::Box::new(gtk::Orientation::Vertical, 6);
    for m in [16] {
        corps.set_margin_top(m);
        corps.set_margin_bottom(m);
        corps.set_margin_start(m);
        corps.set_margin_end(m);
    }
    let entete = gtk::Label::new(None);
    entete.set_ellipsize(gtk::pango::EllipsizeMode::End);
    entete.set_xalign(0.5);
    classe(&entete, "alttab-entete");
    corps.pack_start(&entete, false, false, 0);
    let rangee = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    rangee.set_halign(gtk::Align::Center);
    f.add(&corps);

    let s = Rc::new(Selecteur { ecran, fenetre: f.clone(), entete: entete.clone(), cartes: RefCell::new(Vec::new()), choisie: Cell::new(0), fini: Cell::new(false) });
    if fenetres.is_empty() {
        let l = gtk::Label::new(Some("Aucune fenêtre ouverte"));
        classe(&l, "alttab-vide");
        rangee.add(&l);
    }
    // Au plus ce qui tient à l'écran ; au-delà, on fait défiler la rangée.
    let largeur_ecran = moniteur.map(|g| g.width()).unwrap_or(1920);
    let largeur = largeur_apercu(fenetres.len(), largeur_ecran);
    let hauteur = largeur * 5 / 8;
    entete.set_max_width_chars(((largeur_ecran * 8 / 10) / 9).max(20));
    for (i, fe) in fenetres.iter().enumerate() {
        let carte = gtk::EventBox::new();
        classe(&carte, "alttab-carte");
        // L'aperçu d'abord, le titre dessous, centré.
        let pile = gtk::Box::new(gtk::Orientation::Vertical, 9);
        // Les marges ICI : une EventBox ignore le rembourrage de la feuille,
        // et l'anneau de la carte choisie passerait sous l'aperçu.
        pile.set_margin_top(10);
        pile.set_margin_start(10);
        pile.set_margin_end(10);
        pile.set_margin_bottom(9);
        let nom = if fe.titre.is_empty() { fe.classe.clone() } else { fe.titre.clone() };
        let titre = gtk::Label::new(Some(&nom));
        titre.set_ellipsize(gtk::pango::EllipsizeMode::End);
        titre.set_max_width_chars(1);
        titre.set_width_chars(1);
        titre.set_xalign(0.5);
        classe(&titre, "alttab-titre");
        pile.pack_start(&image_apercu(&s.ecran, fe, largeur, hauteur), true, true, 0);
        pile.pack_start(&titre, false, false, 0);
        pile.set_size_request(largeur, -1);
        carte.add(&pile);
        let s2 = s.clone();
        carte.connect_button_release_event(move |_, _| {
            s2.choisir(i);
            s2.valider();
            glib::Propagation::Stop
        });
        let s3 = s.clone();
        carte.connect_enter_notify_event(move |_, _| {
            s3.choisir(i);
            glib::Propagation::Proceed
        });
        rangee.add(&carte);
        s.cartes.borrow_mut().push((carte, fe.xid, nom));
    }
    let defile = (fenetres.len() as i32) * (largeur + AUTOUR_CARTE) > largeur_ecran * 9 / 10 - 40;
    if defile {
        let fen = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
        fen.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
        fen.set_size_request(largeur_ecran * 9 / 10 - 40, -1);
        fen.add(&rangee);
        corps.pack_start(&fen, false, false, 0);
    } else {
        corps.pack_start(&rangee, false, false, 0);
    }
    s.choisir(depart(fenetres.len(), precedent));
    {
        let s = s.clone();
        natif::sur_signal(natif::SIGUSR1, move || s.avancer(1));
    }
    {
        let s = s.clone();
        natif::sur_signal(natif::SIGUSR2, move || s.avancer(-1));
    }

    f.add_events(gdk::EventMask::KEY_PRESS_MASK | gdk::EventMask::KEY_RELEASE_MASK);
    {
        let s = s.clone();
        f.connect_key_press_event(move |_, ev| {
            let maj = ev.state().contains(gdk::ModifierType::SHIFT_MASK);
            match ev.keyval() {
                gdk::keys::constants::Tab if maj => s.avancer(-1),
                gdk::keys::constants::ISO_Left_Tab => s.avancer(-1),
                gdk::keys::constants::Tab | gdk::keys::constants::Right | gdk::keys::constants::Down => s.avancer(1),
                gdk::keys::constants::Left | gdk::keys::constants::Up => s.avancer(-1),
                gdk::keys::constants::Return | gdk::keys::constants::KP_Enter | gdk::keys::constants::space => s.valider(),
                gdk::keys::constants::Escape => s.annuler(),
                _ => {}
            }
            glib::Propagation::Stop
        });
    }
    {
        let s = s.clone();
        f.connect_key_release_event(move |_, ev| {
            if matches!(ev.keyval(), gdk::keys::constants::Alt_L | gdk::keys::constants::Alt_R | gdk::keys::constants::Meta_L) {
                s.valider();
            }
            glib::Propagation::Stop
        });
    }
    f.show_all();
    if apercu {
        glib::timeout_add_seconds_local_once(8, gtk::main_quit);
        gtk::main();
        return;
    }

    // Le clavier ET le pointeur : les Tab suivants arrivent ici, pas à
    // openbox ; un clic ailleurs annule.
    let essais = Cell::new(40);
    let s2 = s.clone();
    glib::timeout_add_local(Duration::from_millis(15), move || {
        if s2.fini.get() {
            return glib::ControlFlow::Break;
        }
        // Alt lâché pendant que la liste s'ouvrait : on valide tout de suite.
        if !alt_tenu() {
            s2.valider();
            return glib::ControlFlow::Break;
        }
        let Some(fenetre) = s2.fenetre.window().filter(|w| w.is_viewable()) else {
            essais.set(essais.get() - 1);
            return if essais.get() > 0 { glib::ControlFlow::Continue } else { glib::ControlFlow::Break };
        };
        let Some(siege) = gdk::Display::default().and_then(|d| d.default_seat()) else { return glib::ControlFlow::Break };
        if siege.grab(&fenetre, gdk::SeatCapabilities::KEYBOARD, true, None, None, None) == gdk::GrabStatus::Success {
            // Le clavier pris, on surveille encore Alt : un relâchement
            // arrivé avant la prise ne serait jamais vu.
            let s3 = s2.clone();
            glib::timeout_add_local(Duration::from_millis(40), move || {
                if s3.fini.get() {
                    return glib::ControlFlow::Break;
                }
                if !alt_tenu() {
                    s3.valider();
                    return glib::ControlFlow::Break;
                }
                glib::ControlFlow::Continue
            });
            return glib::ControlFlow::Break;
        }
        essais.set(essais.get() - 1);
        if essais.get() > 0 { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
    });
    dire(&format!("alt-tab : {} fenetre(s)", fenetres.len()));
    gtk::main();
    let _ = std::fs::remove_file(&carnet);
}

#[cfg(test)]
mod essais {
    use super::*;

    fn f(xid: u32, reduite: bool) -> Fenetre {
        Fenetre { xid, classe: String::new(), titre: String::new(), reduite }
    }

    #[test]
    fn l_ordre_de_windows() {
        // Empilement : 1 en bas, 4 en haut ; 3 réduite ; 2 active.
        let v = ordonner(vec![f(1, false), f(2, false), f(3, true), f(4, false)], &[1, 3, 4, 2], Some(2));
        assert_eq!(v.iter().map(|x| x.xid).collect::<Vec<_>>(), [2, 4, 1, 3]);
    }

    #[test]
    fn la_taille_des_apercus() {
        assert_eq!(largeur_apercu(2, 1920), APERCU_MAX, "peu de fenêtres : grand");
        assert_eq!(largeur_apercu(5, 1920), 1688 / 5 - AUTOUR_CARTE);
        assert_eq!(largeur_apercu(20, 1920), APERCU_MIN, "beaucoup : la rangée défile");
        assert_eq!(largeur_apercu(0, 1280), APERCU_MAX);
    }

    #[test]
    fn la_carte_de_depart() {
        assert_eq!(depart(0, false), 0);
        assert_eq!(depart(1, false), 0);
        assert_eq!(depart(3, false), 1, "la fenêtre d'avant");
        assert_eq!(depart(3, true), 2, "Alt+Maj+Tab : la dernière");
    }
}
