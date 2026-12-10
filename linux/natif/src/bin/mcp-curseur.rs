//! /usr/lib/grenos/grenos-mcp-curseur : le curseur de Claude, à côté de celui
//! de la personne (23 novembre, en Rust le 10 décembre).
//!
//! Grenofar : « fais que c'est pas ma souris qui bouge, mais un curseur
//! identique au mien, en orange, noté dessus "claude" en blanc sur un petit
//! fond orange opaque ».
//!
//! Une petite fenêtre sans cadre, au-dessus de tout, que les clics
//! TRAVERSENT (forme d'entrée vide) : la flèche du thème de curseurs de la
//! personne, repeinte en orange, et une étiquette « Claude ». grenos-mcp la
//! pilote par l'entrée standard, un ordre JSON par ligne :
//!
//! ```text
//! {"cmd": "aller", "x": 640, "y": 400, "duree": 0.3, "fx": 10, "fy": 20}
//! {"cmd": "clic"}       un anneau qui s'élargit sous la pointe
//! {"cmd": "signe"}      activité : le curseur reste (ou revient) affiché
//! {"cmd": "cacher"}
//! ```
//!
//! Fin de l'entrée (grenos-mcp arrêté) : le curseur disparaît avec lui. Une
//! minute sans ordre : il se cache, et revient au suivant. Sans compositeur,
//! la fenêtre est DÉCOUPÉE à la forme de l'image (SHAPE).

use std::cell::Cell;
use std::collections::VecDeque;
use std::io::BufRead;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gtk::gdk_pixbuf::{Colorspace, Pixbuf};
use gtk::prelude::*;
use gtk::{cairo, gdk, glib};

const ORANGE: (f64, f64, f64) = (0xD9 as f64 / 255.0, 0x77 as f64 / 255.0, 0x57 as f64 / 255.0);
const SOMBRE: (f64, f64, f64) = (0.10, 0.06, 0.05);
const INACTIF: Duration = Duration::from_secs(60);
const MARGE: f64 = 18.0;

/// La flèche du thème de curseurs, à la taille de l'écran, et sa pointe.
fn fleche_de_la_personne() -> Option<(Pixbuf, i32, i32)> {
    let d = gdk::Display::default()?;
    ["default", "left_ptr", "arrow"].iter().find_map(|nom| {
        let c = gdk::Cursor::from_name(&d, nom)?;
        let i = c.image()?;
        let hx = i.option("x_hot").and_then(|v| v.parse().ok()).unwrap_or(0);
        let hy = i.option("y_hot").and_then(|v| v.parse().ok()).unwrap_or(0);
        Some((i, hx, hy))
    })
}

fn luminance(r: u8, g: u8, b: u8) -> f64 {
    0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64
}

/// La même flèche, en orange : le CORPS prend l'orange, le contour reste.
/// Breeze (corps blanc) comme Adwaita (corps noir) : le corps est la teinte
/// la plus fréquente des points opaques.
fn repeindre_en_orange(image: &Pixbuf) -> Pixbuf {
    let image = if image.has_alpha() { image.clone() } else { image.add_alpha(false, 0, 0, 0).unwrap_or_else(|_| image.clone()) };
    let (l, h, pas, canaux) = (image.width() as usize, image.height() as usize, image.rowstride() as usize, image.n_channels() as usize);
    let mut p = image.read_pixel_bytes().to_vec();
    let (mut clairs, mut sombres) = (0, 0);
    for y in 0..h {
        for x in 0..l {
            let i = y * pas + x * canaux;
            if i + 3 < p.len() && p[i + 3] > 200 {
                if luminance(p[i], p[i + 1], p[i + 2]) > 127.0 { clairs += 1 } else { sombres += 1 }
            }
        }
    }
    let o = [ORANGE.0, ORANGE.1, ORANGE.2].map(|c| (c * 255.0) as i32);
    let noir = [SOMBRE.0, SOMBRE.1, SOMBRE.2].map(|c| (c * 255.0) as i32);
    let blanc = [255, 255, 255];
    let (haut, bas) = if clairs >= sombres { (o, noir) } else { (blanc, o) };
    for y in 0..h {
        for x in 0..l {
            let i = y * pas + x * canaux;
            if i + 3 >= p.len() || p[i + 3] == 0 {
                continue;
            }
            let t = luminance(p[i], p[i + 1], p[i + 2]) / 255.0;
            for k in 0..3 {
                p[i + k] = (bas[k] as f64 + (haut[k] - bas[k]) as f64 * t) as u8;
            }
        }
    }
    Pixbuf::from_bytes(&glib::Bytes::from_owned(p), Colorspace::Rgb, true, 8, l as i32, h as i32, pas as i32)
}

struct Curseur {
    fenetre: gtk::Window,
    fleche: Option<(Pixbuf, i32, i32)>,
    etiquette: (f64, f64),
    largeur: i32,
    hauteur: i32,
    transparent: bool,
    position: Cell<Option<(f64, f64)>>,
    visible: Cell<bool>,
    anim: Cell<Option<(f64, f64, f64, f64, Instant, f64)>>,
    anneau: Cell<u32>,
    dernier: Cell<Instant>,
}

impl Curseur {
    fn image(&self) -> Option<cairo::ImageSurface> {
        let s = cairo::ImageSurface::create(cairo::Format::ARgb32, self.largeur, self.hauteur).ok()?;
        let cr = cairo::Context::new(&s).ok()?;
        let a = self.anneau.get();
        if a > 0 {
            cr.set_source_rgb(ORANGE.0, ORANGE.1, ORANGE.2);
            cr.set_line_width(3.0);
            cr.arc(MARGE, MARGE, 4.0 + a as f64 * 1.6, 0.0, std::f64::consts::TAU);
            let _ = cr.stroke();
        }
        let (ex, ey) = self.etiquette;
        cr.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(11.5);
        let lt = cr.text_extents("Claude").map(|m| m.x_advance()).unwrap_or(40.0) + 14.0;
        let (ht, r) = (19.0, 6.0);
        let pi = std::f64::consts::PI;
        cr.new_sub_path();
        cr.arc(ex + lt - r, ey + r, r, -pi / 2.0, 0.0);
        cr.arc(ex + lt - r, ey + ht - r, r, 0.0, pi / 2.0);
        cr.arc(ex + r, ey + ht - r, r, pi / 2.0, pi);
        cr.arc(ex + r, ey + r, r, pi, 3.0 * pi / 2.0);
        cr.close_path();
        cr.set_source_rgb(ORANGE.0, ORANGE.1, ORANGE.2);
        let _ = cr.fill();
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.move_to(ex + 7.0, ey + 13.5);
        let _ = cr.show_text("Claude");
        if let Some((f, hx, hy)) = &self.fleche {
            cr.set_source_pixbuf(f, MARGE - *hx as f64, MARGE - *hy as f64);
            let _ = cr.paint();
        } else {
            // Aucun thème de curseurs : une flèche dessinée, comme sous Windows.
            let points = [(0.0, 0.0), (0.0, 22.0), (6.0, 17.0), (10.0, 26.0), (14.0, 24.0), (10.0, 15.0), (17.0, 15.0)];
            cr.move_to(MARGE + points[0].0, MARGE + points[0].1);
            for (x, y) in &points[1..] {
                cr.line_to(MARGE + x, MARGE + y);
            }
            cr.close_path();
            cr.set_source_rgb(ORANGE.0, ORANGE.1, ORANGE.2);
            let _ = cr.fill_preserve();
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.set_line_width(1.5);
            let _ = cr.stroke();
        }
        drop(cr);
        Some(s)
    }

    /// La forme de la fenêtre = l'image ; et AUCUNE forme pour la souris.
    fn decouper(&self) {
        let Some(w) = self.fenetre.window() else { return };
        w.input_shape_combine_region(&cairo::Region::create(), 0, 0);
        if !self.transparent {
            if let Some(region) = self.image().and_then(|s| { use gdk::prelude::GdkSurfaceExt; s.create_region() }) {
                w.shape_combine_region(Some(&region), 0, 0);
            }
        }
    }

    fn poser(&self, x: f64, y: f64) {
        self.position.set(Some((x, y)));
        self.fenetre.move_((x.round() - MARGE) as i32, (y.round() - MARGE) as i32);
    }

    fn montrer(&self) {
        if !self.visible.replace(true) {
            if let Some((x, y)) = self.position.get() {
                self.poser(x, y);
            }
        }
        if let Some(w) = self.fenetre.window() {
            w.raise();
        }
    }

    fn cacher(&self) {
        self.visible.set(false);
        self.fenetre.move_(-10000, -10000);
    }
}

fn pas_anim(c: &Rc<Curseur>) -> glib::ControlFlow {
    let Some((x0, y0, x1, y1, t0, duree)) = c.anim.get() else { return glib::ControlFlow::Break };
    let f = if duree <= 0.0 { 1.0 } else { (t0.elapsed().as_secs_f64() / duree).min(1.0) };
    // part et freine en douceur
    let e = if f < 0.5 { 4.0 * f.powi(3) } else { 1.0 - (-2.0 * f + 2.0).powi(3) / 2.0 };
    c.poser(x0 + (x1 - x0) * e, y0 + (y1 - y0) * e);
    if f < 1.0 {
        return glib::ControlFlow::Continue;
    }
    c.anim.set(None);
    glib::ControlFlow::Break
}

fn executer(c: &Rc<Curseur>, ligne: &str) -> bool {
    let Ok(ordre) = serde_json::from_str::<serde_json::Value>(ligne) else { return true };
    c.dernier.set(Instant::now());
    match ordre["cmd"].as_str() {
        Some("aller") => {
            let (Some(x1), Some(y1)) = (ordre["x"].as_f64(), ordre["y"].as_f64()) else { return true };
            let duree = ordre["duree"].as_f64().unwrap_or(0.3);
            // Première apparition : il SORT de la souris de la personne.
            let (x0, y0) = c.position.get().unwrap_or((ordre["fx"].as_f64().unwrap_or(x1), ordre["fy"].as_f64().unwrap_or(y1)));
            if !c.visible.get() {
                c.poser(x0, y0);
            }
            c.montrer();
            if duree <= 0.0 || ((x1 - x0).abs() < 1.0 && (y1 - y0).abs() < 1.0) {
                c.anim.set(None);
                c.poser(x1, y1);
                return true;
            }
            let en_cours = c.anim.get().is_some();
            c.anim.set(Some((x0, y0, x1, y1, Instant::now(), duree)));
            if !en_cours {
                let c2 = c.clone();
                glib::timeout_add_local(Duration::from_millis(10), move || pas_anim(&c2));
            }
        }
        Some("clic") => {
            c.montrer();
            c.anneau.set(1);
            let c2 = c.clone();
            glib::timeout_add_local(Duration::from_millis(22), move || {
                let a = c2.anneau.get() + 1;
                c2.anneau.set(if a > 9 { 0 } else { a });
                c2.decouper();
                c2.fenetre.queue_draw();
                if c2.anneau.get() != 0 { glib::ControlFlow::Continue } else { glib::ControlFlow::Break }
            });
        }
        Some("signe") => {
            if c.position.get().is_some() {
                c.montrer();
            }
        }
        Some("cacher") => c.cacher(),
        Some("quitter") => return false,
        _ => {}
    }
    true
}

fn main() {
    if gtk::init().is_err() || gdk::Display::default().is_none() {
        eprintln!("grenos-mcp-curseur : pas d'ecran X");
        std::process::exit(1);
    }
    let fleche = fleche_de_la_personne().map(|(i, hx, hy)| (repeindre_en_orange(&i), hx, hy));
    let (lf, tf) = fleche.as_ref().map(|(f, _, _)| (f.width() as f64, f.height() as f64)).unwrap_or((16.0, 24.0));
    let etiquette = (MARGE + lf * 0.55, MARGE + tf * 0.70);
    let (largeur, hauteur) = ((MARGE + lf * 0.55 + 66.0) as i32, (MARGE + tf * 0.70 + 24.0) as i32);
    let f = gtk::Window::new(gtk::WindowType::Popup);
    f.set_title("grenos-curseur-claude");
    f.set_app_paintable(true);
    f.set_decorated(false);
    f.set_accept_focus(false);
    f.set_keep_above(true);
    f.set_skip_taskbar_hint(true);
    f.set_skip_pager_hint(true);
    f.set_type_hint(gdk::WindowTypeHint::Tooltip);
    f.set_default_size(largeur, hauteur);
    f.set_size_request(largeur, hauteur);
    let ecran = WidgetExt::screen(&f);
    let visuel = ecran.as_ref().filter(|e| e.is_composited()).and_then(|e| e.rgba_visual());
    let transparent = visuel.is_some();
    if let Some(v) = &visuel {
        f.set_visual(Some(v));
    }
    let c = Rc::new(Curseur {
        fenetre: f.clone(), fleche, etiquette, largeur, hauteur, transparent,
        position: Cell::new(None), visible: Cell::new(false), anim: Cell::new(None), anneau: Cell::new(0), dernier: Cell::new(Instant::now()),
    });
    {
        let c2 = c.clone();
        f.connect_draw(move |_, cr| {
            cr.set_operator(cairo::Operator::Source);
            if !c2.transparent {
                // Sans transparence, les bords adoucis se posent sur du sombre.
                cr.set_source_rgb(SOMBRE.0, SOMBRE.1, SOMBRE.2);
                let _ = cr.paint();
                cr.set_operator(cairo::Operator::Over);
            }
            if let Some(s) = c2.image() {
                let _ = cr.set_source_surface(&s, 0.0, 0.0);
                let _ = cr.paint();
            }
            glib::Propagation::Stop
        });
        let c2 = c.clone();
        f.connect_realize(move |_| c2.decouper());
    }
    f.move_(-10000, -10000);
    f.show_all();
    {
        let c2 = c.clone();
        glib::timeout_add_local(Duration::from_millis(700), move || {
            if c2.visible.get() {
                if c2.dernier.get().elapsed() > INACTIF {
                    c2.cacher();
                } else if let Some(w) = c2.fenetre.window() {
                    w.raise(); // openbox remonte ses fenêtres au clic : on reste au-dessus
                }
            }
            glib::ControlFlow::Continue
        });
    }
    // Les ordres : lus par un fil, exécutés dans la boucle de GTK.
    let file: Arc<Mutex<VecDeque<Option<String>>>> = Arc::new(Mutex::new(VecDeque::new()));
    {
        let file = file.clone();
        std::thread::spawn(move || {
            for ligne in std::io::stdin().lock().lines() {
                let Ok(l) = ligne else { break };
                file.lock().unwrap_or_else(|e| e.into_inner()).push_back(Some(l));
            }
            file.lock().unwrap_or_else(|e| e.into_inner()).push_back(None);
        });
    }
    {
        let c2 = c.clone();
        glib::timeout_add_local(Duration::from_millis(5), move || {
            let ordres: Vec<Option<String>> = file.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect();
            for o in ordres {
                match o {
                    Some(l) if executer(&c2, &l) => {}
                    _ => {
                        gtk::main_quit();
                        return glib::ControlFlow::Break;
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }
    println!("pret");
    gtk::main();
}
