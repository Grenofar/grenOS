//! /usr/bin/grenos-capture : une capture d'écran, puis un APERÇU qui demande
//! quoi en faire (23 novembre, en Rust le 10 décembre).
//!
//! Grenofar : « quand on prend un screenshot, fais qu'on ait un aperçu et
//! qu'on puisse choisir entre enregistrer, recadrer ou copier seulement ».
//!
//! ```text
//! Enregistrer   dans Images › Captures d'écran, puis la fenêtre se ferme
//! Recadrer      tirer un cadre sur l'aperçu à la souris, Entrée pour garder
//! Copier        dans le presse-papier seulement — rien n'est écrit sur le
//!               disque —, on colle avec Ctrl+V
//! grenos-capture zone      une zone choisie à la souris   (Maj+Impr., Win+Maj+S)
//! grenos-capture ecran     tous les écrans                (Impr. écran)
//! grenos-capture fenetre   la fenêtre active              (Alt+Impr. écran)
//! ```
//!
//! Ctrl+S enregistrer, Ctrl+C copier, R recadrer, Échap fermer (ou annuler
//! le recadrage). Après « Copier », le programme reste, fenêtre fermée, tant
//! que l'image est dans le presse-papier : sous X, c'est le programme qui a
//! copié qui GARDE l'image et la donne à qui la colle.

use std::cell::{Cell, RefCell};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::Instant;

use gtk::gdk_pixbuf::Pixbuf;
use gtk::prelude::*;
use gtk::{gdk, glib};

fn prevenir(titre: &str, texte: &str) {
    let _ = Command::new("notify-send").args(["--app-name=grenOS", "--icon=applets-screenshooter", titre, texte])
        .stdout(Stdio::null()).stderr(Stdio::null()).status();
}

fn dire(texte: &str) {
    let _ = Command::new("grenos-dire").arg(format!("capture : {texte}")).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Le fichier PNG de la capture, ou None si on a annulé (Échap).
fn capturer(option: &str) -> Option<std::path::PathBuf> {
    let dossier = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| "/tmp".into());
    let image = dossier.join(format!("grenos-capture-{}.png", std::process::id()));
    // --save avec un chemin : xfce4-screenshooter enregistre sans rien demander.
    let _ = Command::new("xfce4-screenshooter").arg(option).arg("--save").arg(&image).stdout(Stdio::null()).stderr(Stdio::null()).status();
    image.exists().then_some(image)
}

fn dossier_captures() -> std::path::PathBuf {
    let images = glib::user_special_dir(glib::UserDirectory::Pictures)
        .unwrap_or_else(|| natif::maison().join("Images"));
    let d = images.join("Captures d'écran");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// « Capture du 2026-12-10 à 08.12.45.png »
fn nom_du_fichier() -> String {
    glib::DateTime::now_local().ok().and_then(|d| d.format("Capture du %Y-%m-%d à %H.%M.%S.png").ok())
        .map(|s| s.to_string()).unwrap_or_else(|| "Capture.png".into())
}

/// (x, y, largeur, hauteur) dans l'image.
type Cadre = (f64, f64, f64, f64);

struct Apercu {
    fenetre: gtk::Window,
    dessin: gtk::DrawingArea,
    note: gtk::Label,
    image: RefCell<Pixbuf>,
    recadrage: Cell<bool>,
    cadre: Cell<Option<Cadre>>,
    depart: Cell<Option<(f64, f64)>>,
    copiee: Cell<bool>,
    max: (f64, f64),
    boutons: Vec<gtk::Button>, // enregistrer, recadrer, copier, garder, annuler
}

impl Apercu {
    fn echelle(&self) -> f64 {
        let i = self.image.borrow();
        let (l, h) = (i.width() as f64, i.height() as f64);
        1.0f64.min(self.max.0 / l).min(self.max.1 / h)
    }

    fn mettre_a_jour(&self) {
        let e = self.echelle();
        let (l, h) = { let i = self.image.borrow(); (i.width(), i.height()) };
        self.dessin.set_size_request(((l as f64 * e) as i32).max(1), ((h as f64 * e) as i32).max(1));
        self.fenetre.resize(1, 1);
        let r = self.recadrage.get();
        for b in &self.boutons[..3] {
            b.set_visible(!r);
        }
        self.boutons[3].set_visible(r);
        self.boutons[4].set_visible(r);
        self.boutons[3].set_sensitive(self.cadre.get().is_some_and(|c| c.2 > 2.0 && c.3 > 2.0));
        if r {
            self.note.set_text("Tire un cadre sur l'image avec la souris, puis « Garder ce cadre » (Entrée).");
        } else {
            self.note.set_text(&format!("{l} × {h} pixels — Ctrl+S enregistrer · R recadrer · Ctrl+C copier · Échap fermer"));
        }
        self.dessin.queue_draw();
    }

    fn vers_image(&self, x: f64, y: f64) -> (f64, f64) {
        let e = self.echelle();
        let i = self.image.borrow();
        ((x / e).clamp(0.0, i.width() as f64), (y / e).clamp(0.0, i.height() as f64))
    }

    fn basculer_recadrage(&self, actif: Option<bool>) {
        self.recadrage.set(actif.unwrap_or(!self.recadrage.get()));
        self.cadre.set(None);
        self.depart.set(None);
        self.mettre_a_jour();
    }

    fn appliquer_cadre(&self) {
        let Some((x, y, l, h)) = self.cadre.get() else { return };
        let (x, y) = (x.round() as i32, y.round() as i32);
        let neuve = {
            let i = self.image.borrow();
            let l = (l.round() as i32).min(i.width() - x);
            let h = (h.round() as i32).min(i.height() - y);
            if l < 3 || h < 3 {
                return;
            }
            dire(&format!("recadree en {l}x{h}"));
            i.new_subpixbuf(x, y, l, h).copy()
        };
        if let Some(n) = neuve {
            *self.image.borrow_mut() = n;
        }
        self.basculer_recadrage(Some(false));
    }

    fn enregistrer(&self) {
        let nom = nom_du_fichier();
        let chemin = dossier_captures().join(&nom);
        if let Err(e) = self.image.borrow().savev(&chemin, "png", &[]) {
            self.note.set_text(&format!("Pas enregistrée : {}", e.message()));
            return;
        }
        dire("enregistree");
        prevenir("Capture enregistrée", &format!("Images › Captures d'écran › {nom}"));
        self.fenetre.close();
    }

    fn copier(&self) {
        let presse = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        presse.set_image(&*self.image.borrow());
        let pose = Instant::now();
        // Notre propre copie déclenche aussi ce signal : on l'ignore. Toute
        // copie ensuite remplace l'image : plus rien à garder.
        presse.connect_local("owner-change", false, move |_| {
            if pose.elapsed().as_secs_f64() > 0.5 {
                gtk::main_quit();
            }
            None
        });
        self.copiee.set(true);
        dire("copiee seulement");
        prevenir("Capture copiée", "Colle-la avec Ctrl+V. Elle n'est enregistrée nulle part.");
        self.fenetre.close();
    }
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "zone".into());
    let option = match mode.as_str() {
        "zone" => "--region",
        "ecran" => "--fullscreen",
        "fenetre" => "--window",
        _ => {
            eprintln!("usage : grenos-capture zone|ecran|fenetre");
            std::process::exit(2);
        }
    };
    let Some(fichier) = capturer(option) else { return };
    if gtk::init().is_err() {
        std::process::exit(1);
    }
    let image = Pixbuf::from_file(&fichier);
    let _ = std::fs::remove_file(&fichier);
    let image = match image {
        Ok(i) => i,
        Err(e) => {
            prevenir("Capture impossible", &e.to_string());
            std::process::exit(1);
        }
    };

    let f = gtk::Window::new(gtk::WindowType::Toplevel);
    f.set_title("Capture d'écran");
    f.set_icon_name(Some("applets-screenshooter"));
    f.set_keep_above(true);
    f.set_position(gtk::WindowPosition::Center);
    let zone = gdk::Display::default().and_then(|d| d.primary_monitor().or_else(|| d.monitor(0))).map(|m| m.workarea());
    let max = zone.map(|z| (z.width() as f64 * 0.72, z.height() as f64 * 0.66)).unwrap_or((1280.0, 700.0));
    let boite = gtk::Box::new(gtk::Orientation::Vertical, 10);
    for m in [12] {
        boite.set_margin_top(m);
        boite.set_margin_bottom(m);
        boite.set_margin_start(m);
        boite.set_margin_end(m);
    }
    f.add(&boite);
    let dessin = gtk::DrawingArea::new();
    dessin.add_events(gdk::EventMask::BUTTON_PRESS_MASK | gdk::EventMask::BUTTON_RELEASE_MASK | gdk::EventMask::POINTER_MOTION_MASK);
    boite.pack_start(&dessin, true, true, 0);
    let note = gtk::Label::new(None);
    note.set_xalign(0.0);
    note.style_context().add_class("dim-label");
    boite.pack_start(&note, false, false, 0);
    let rangee = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    boite.pack_start(&rangee, false, false, 0);
    let bouton = |texte: &str, principal: bool| {
        let b = gtk::Button::with_label(texte);
        if principal {
            b.style_context().add_class("suggested-action");
        }
        rangee.pack_start(&b, false, false, 0);
        b
    };
    let boutons = vec![bouton("Enregistrer", true), bouton("Recadrer", false), bouton("Copier", false), bouton("Garder ce cadre", true), bouton("Ne pas recadrer", false)];
    let fermer = gtk::Button::with_label("Fermer");
    rangee.pack_end(&fermer, false, false, 0);

    let (l, h) = (image.width(), image.height());
    let a = Rc::new(Apercu {
        fenetre: f.clone(), dessin: dessin.clone(), note, image: RefCell::new(image), recadrage: Cell::new(false),
        cadre: Cell::new(None), depart: Cell::new(None), copiee: Cell::new(false), max, boutons,
    });
    {
        let a2 = a.clone();
        a.boutons[0].connect_clicked(move |_| a2.enregistrer());
        let a2 = a.clone();
        a.boutons[1].connect_clicked(move |_| a2.basculer_recadrage(None));
        let a2 = a.clone();
        a.boutons[2].connect_clicked(move |_| a2.copier());
        let a2 = a.clone();
        a.boutons[3].connect_clicked(move |_| a2.appliquer_cadre());
        let a2 = a.clone();
        a.boutons[4].connect_clicked(move |_| a2.basculer_recadrage(Some(false)));
        let f2 = f.clone();
        fermer.connect_clicked(move |_| f2.close());
    }
    {
        let a2 = a.clone();
        dessin.connect_draw(move |_, cr| {
            let e = a2.echelle();
            let i = a2.image.borrow();
            cr.save().ok();
            cr.scale(e, e);
            cr.set_source_pixbuf(&i, 0.0, 0.0);
            let _ = cr.paint();
            cr.restore().ok();
            if a2.recadrage.get() {
                let (l, h) = (i.width() as f64 * e, i.height() as f64 * e);
                cr.set_source_rgba(0.0, 0.0, 0.0, 0.45);
                if let Some((x, y, cl, ch)) = a2.cadre.get().map(|c| (c.0 * e, c.1 * e, c.2 * e, c.3 * e)) {
                    // Quatre bandes autour du cadre : l'image hors du cadre
                    // s'assombrit, le cadre reste net.
                    for (bx, by, bl, bh) in [(0.0, 0.0, l, y), (0.0, y + ch, l, h - y - ch), (0.0, y, x, ch), (x + cl, y, l - x - cl, ch)] {
                        if bl > 0.0 && bh > 0.0 {
                            cr.rectangle(bx, by, bl, bh);
                        }
                    }
                    let _ = cr.fill();
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
                    cr.set_line_width(2.0);
                    cr.rectangle(x + 1.0, y + 1.0, (cl - 2.0).max(0.0), (ch - 2.0).max(0.0));
                    let _ = cr.stroke();
                } else {
                    cr.rectangle(0.0, 0.0, l, h);
                    let _ = cr.fill();
                }
            }
            glib::Propagation::Proceed
        });
        let a2 = a.clone();
        dessin.connect_button_press_event(move |_, ev| {
            if !a2.recadrage.get() {
                a2.basculer_recadrage(Some(true)); // un clic sur l'image le commence
            }
            let (x, y) = ev.position();
            let p = a2.vers_image(x, y);
            a2.depart.set(Some(p));
            a2.cadre.set(Some((p.0, p.1, 0.0, 0.0)));
            a2.mettre_a_jour();
            glib::Propagation::Stop
        });
        let a2 = a.clone();
        dessin.connect_motion_notify_event(move |_, ev| {
            let Some((x0, y0)) = a2.depart.get() else { return glib::Propagation::Proceed };
            let (x, y) = ev.position();
            let (x1, y1) = a2.vers_image(x, y);
            a2.cadre.set(Some((x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs())));
            a2.mettre_a_jour();
            glib::Propagation::Stop
        });
        let a2 = a.clone();
        dessin.connect_button_release_event(move |_, _| {
            a2.depart.set(None);
            glib::Propagation::Stop
        });
    }
    {
        let a2 = a.clone();
        f.connect_key_press_event(move |_, ev| {
            let ctrl = ev.state().contains(gdk::ModifierType::CONTROL_MASK);
            use gdk::keys::constants as k;
            let touche = ev.keyval();
            if touche == k::Escape {
                if a2.recadrage.get() { a2.basculer_recadrage(Some(false)) } else { a2.fenetre.close() }
            } else if a2.recadrage.get() && (touche == k::Return || touche == k::KP_Enter) {
                a2.appliquer_cadre();
            } else if ctrl && (touche == k::s || touche == k::S) {
                a2.enregistrer();
            } else if ctrl && (touche == k::c || touche == k::C) {
                a2.copier();
            } else if !ctrl && (touche == k::r || touche == k::R) && !a2.recadrage.get() {
                a2.basculer_recadrage(Some(true));
            } else {
                return glib::Propagation::Proceed;
            }
            glib::Propagation::Stop
        });
        let a2 = a.clone();
        f.connect_destroy(move |_| {
            // Copiée : on reste (sans fenêtre) pour garder le presse-papier.
            if !a2.copiee.get() {
                gtk::main_quit();
            }
        });
    }
    a.mettre_a_jour();
    f.show_all();
    a.mettre_a_jour();
    f.present();
    dire(&format!("apercu ouvert {l}x{h}"));
    gtk::main();
}
