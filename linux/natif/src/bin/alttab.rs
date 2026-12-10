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

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gtk::gdk_pixbuf::{Colorspace, InterpType, Pixbuf};
use gtk::prelude::*;
use gtk::{gdk, glib};
use natif::fenetres::{Ecran, Fenetre};
use natif::{classe, dire, image_de};

const LARGEUR_APERCU: i32 = 240;
const HAUTEUR_APERCU: i32 = 150;
const ICONE: i32 = 20;

const STYLE: &str = r#"
#alttab { background-color: alpha(@fond, 0.97); border: 1px solid @bord-clair; border-radius: 14px; }
.alttab-carte {
    padding: 10px; margin: 6px; border-radius: 12px;
    border: 2px solid transparent; background-color: transparent;
    transition: background-color 120ms ease, border-color 120ms ease;
}
.alttab-carte:hover { background-color: @survol; }
.alttab-choisie { background-color: alpha(@accent, 0.16); border-color: @accent; }
.alttab-titre { color: @texte; font-size: 13px; font-weight: 600; }
.alttab-apercu { border-radius: 8px; background-color: alpha(@texte, 0.05); }
.alttab-vide { color: @texte-faible; font-size: 15px; padding: 24px 40px; }
"#;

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

/// L'aperçu, réduit pour tenir dans la carte sans la déformer.
fn image_apercu(ecran: &Ecran, f: &Fenetre) -> gtk::Widget {
    let cadre = gtk::Box::new(gtk::Orientation::Vertical, 0);
    cadre.set_size_request(LARGEUR_APERCU, HAUTEUR_APERCU);
    classe(&cadre, "alttab-apercu");
    let image = (!f.reduite)
        .then(|| ecran.apercu(f.xid, LARGEUR_APERCU as u32 * 2))
        .flatten()
        .map(|(rgba, l, h)| {
            let p = pixbuf(rgba, l, h);
            let echelle = (LARGEUR_APERCU as f64 / l as f64).min(HAUTEUR_APERCU as f64 / h as f64);
            let (nl, nh) = (((l as f64) * echelle).max(1.0) as i32, ((h as f64) * echelle).max(1.0) as i32);
            gtk::Image::from_pixbuf(p.scale_simple(nl, nh, InterpType::Bilinear).as_ref())
        })
        .or_else(|| {
            // Réduite, ou rien à lire : sa grande icône, au milieu.
            ecran.icone(f.xid, 96).map(|(rgba, l, h)| {
                let p = pixbuf(rgba, l, h);
                gtk::Image::from_pixbuf(p.scale_simple(72, 72, InterpType::Bilinear).as_ref())
            }).or_else(|| image_de(&[&f.classe.to_lowercase(), "application-x-executable"], 72))
        });
    if let Some(i) = image {
        i.set_valign(gtk::Align::Center);
        i.set_vexpand(true);
        cadre.pack_start(&i, true, true, 0);
    }
    cadre.upcast()
}

struct Selecteur {
    ecran: Ecran,
    fenetre: gtk::Window,
    cartes: RefCell<Vec<(gtk::EventBox, u32)>>,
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
        for (j, (c, _)) in cartes.iter().enumerate() {
            let s = c.style_context();
            if j == i { s.add_class("alttab-choisie") } else { s.remove_class("alttab-choisie") }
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
        let xid = self.cartes.borrow().get(self.choisie.get()).map(|(_, x)| *x);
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
    let rangee = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    for m in [10] {
        rangee.set_margin_top(m);
        rangee.set_margin_bottom(m);
        rangee.set_margin_start(m);
        rangee.set_margin_end(m);
    }
    f.add(&rangee);

    let s = Rc::new(Selecteur { ecran, fenetre: f.clone(), cartes: RefCell::new(Vec::new()), choisie: Cell::new(0), fini: Cell::new(false) });
    if fenetres.is_empty() {
        let l = gtk::Label::new(Some("Aucune fenêtre ouverte"));
        classe(&l, "alttab-vide");
        rangee.add(&l);
    }
    // Au plus ce qui tient à l'écran ; au-delà, on fait défiler la rangée.
    let largeur_ecran = moniteur.map(|g| g.width()).unwrap_or(1920);
    for (i, fe) in fenetres.iter().enumerate() {
        let carte = gtk::EventBox::new();
        classe(&carte, "alttab-carte");
        let pile = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let tete = gtk::Box::new(gtk::Orientation::Horizontal, 7);
        let icone = s.ecran.icone(fe.xid, ICONE as u32 * 2)
            .map(|(rgba, l, h)| gtk::Image::from_pixbuf(pixbuf(rgba, l, h).scale_simple(ICONE, ICONE, InterpType::Bilinear).as_ref()))
            .or_else(|| image_de(&[&fe.classe.to_lowercase(), "application-x-executable"], ICONE));
        if let Some(icone) = icone {
            tete.pack_start(&icone, false, false, 0);
        }
        let titre = gtk::Label::new(Some(if fe.titre.is_empty() { &fe.classe } else { &fe.titre }));
        titre.set_ellipsize(gtk::pango::EllipsizeMode::End);
        titre.set_max_width_chars(26);
        titre.set_xalign(0.0);
        classe(&titre, "alttab-titre");
        tete.pack_start(&titre, true, true, 0);
        pile.pack_start(&tete, false, false, 0);
        pile.pack_start(&image_apercu(&s.ecran, fe), true, true, 0);
        carte.add(&pile);
        carte.set_tooltip_text(Some(&fe.titre));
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
        s.cartes.borrow_mut().push((carte, fe.xid));
    }
    let defile = (fenetres.len() as i32) * (LARGEUR_APERCU + 32) + 20 > largeur_ecran - 80;
    if defile {
        f.remove(&rangee);
        let fen = gtk::ScrolledWindow::new(None::<&gtk::Adjustment>, None::<&gtk::Adjustment>);
        fen.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
        fen.set_size_request(largeur_ecran - 80, -1);
        fen.add(&rangee);
        f.add(&fen);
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
    fn la_carte_de_depart() {
        assert_eq!(depart(0, false), 0);
        assert_eq!(depart(1, false), 0);
        assert_eq!(depart(3, false), 1, "la fenêtre d'avant");
        assert_eq!(depart(3, true), 2, "Alt+Maj+Tab : la dernière");
    }
}
