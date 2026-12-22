//! Le chargement, entre la connexion et la Console : un fond sombre et un
//! anneau, tout de suite (GTK seul, sans moteur web). Il couvre tous les écrans
//! tant que la Console n'a pas dessiné sa page, puis elle l'arrête
//! (console::console_prete). Jamais plus de 45 secondes.

use gtk::{cairo, gdk};
use gtk::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use x11_dl::xlib;

/// Le fond : #05060a, comme la page (« .ouverture », connexion.css).
const FOND: [u8; 3] = [5, 6, 10];

/// Peindre l'écran nu de la même couleur, sans flèche : c'est lui qu'on voit
/// quand l'écran de connexion est parti et que rien n'est encore ouvert. Le
/// serveur X garde les deux après la fin du programme.
pub fn peindre_la_racine() {
    let Ok(x) = xlib::Xlib::open() else { return };
    // SAFETY : une connexion à soi, ouverte et fermée ici.
    unsafe {
        let d = (x.XOpenDisplay)(std::ptr::null());
        if d.is_null() { return; }
        let racine = (x.XDefaultRootWindow)(d);
        let mut c: xlib::XColor = std::mem::zeroed();
        [c.red, c.green, c.blue] = FOND.map(|v| v as u16 * 257);
        if (x.XAllocColor)(d, (x.XDefaultColormap)(d, (x.XDefaultScreen)(d)), &mut c) != 0 {
            (x.XSetWindowBackground)(d, racine, c.pixel);
            (x.XClearWindow)(d, racine);
        }
        // Une flèche d'un point, transparent.
        let vide = (x.XCreateBitmapFromData)(d, racine, [0].as_ptr(), 1, 1);
        if vide != 0 {
            let mut noir: xlib::XColor = std::mem::zeroed();
            let mut noir2 = noir;
            let fleche = (x.XCreatePixmapCursor)(d, vide, vide, &mut noir, &mut noir2, 0, 0);
            (x.XDefineCursor)(d, racine, fleche);
            (x.XFreeCursor)(d, fleche);
            (x.XFreePixmap)(d, vide);
        }
        (x.XCloseDisplay)(d);
    }
}

/// Tous les écrans ensemble, et celui où tourne l'anneau.
fn ecrans(d: &gdk::Display) -> Option<(gdk::Rectangle, gdk::Rectangle)> {
    let principal = d.primary_monitor().or_else(|| d.monitor(0))?.geometry();
    let tout = (0..d.n_monitors()).filter_map(|i| d.monitor(i)).fold(principal, |t, m| t.union(&m.geometry()));
    // Pendant un changement de définition, un écran peut n'avoir aucune taille.
    (principal.width() > 1 && principal.height() > 1).then_some((tout, principal))
}

pub fn ouvrir() {
    if gtk::init().is_err() { return; }
    peindre_la_racine();
    let (Some(d), Some(e)) = (gdk::Display::default(), gdk::Screen::default()) else { return };
    let Some(depart) = ecrans(&d) else { return };
    let vue = Rc::new(Cell::new(depart));
    let debut = Instant::now();

    // Une seule fenêtre pour tous les écrans. Hors du gestionnaire de
    // fenêtres : il n'est pas encore là.
    let f = gtk::Window::new(gtk::WindowType::Popup);
    f.set_app_paintable(true);
    f.set_accept_focus(false);
    f.set_default_size(depart.0.width(), depart.0.height());
    f.move_(depart.0.x(), depart.0.y());
    let v = vue.clone();
    f.connect_draw(move |_, c| {
        let (tout, p) = v.get();
        let [r, g, b] = FOND.map(|v| v as f64 / 255.0);
        c.set_source_rgb(r, g, b);
        let _ = c.paint();
        c.translate((p.x() - tout.x()) as f64, (p.y() - tout.y()) as f64);
        anneau(c, p.width() as f64, p.height() as f64, debut.elapsed().as_secs_f64());
        gtk::glib::Propagation::Stop
    });
    f.realize();
    if let Some(x) = f.window() { x.set_cursor(gdk::Cursor::for_display(&d, gdk::CursorType::BlankCursor).as_ref()); }
    f.show_all();

    // La session règle l'écran pendant ce temps (définition, fréquence) : on
    // suit. Ce qui se découvre entre-temps est la racine, de la même couleur.
    let (f2, v) = (f.clone(), vue.clone());
    let suivre = Rc::new(move || {
        let Some(n) = ecrans(&d).filter(|n| *n != v.get()) else { return };
        v.set(n);
        f2.move_(n.0.x(), n.0.y());
        f2.resize(n.0.width(), n.0.height());
        f2.queue_draw();
    });
    let s = suivre.clone();
    e.connect_monitors_changed(move |_| s());
    e.connect_size_changed(move |_| suivre());

    gtk::glib::timeout_add_local(Duration::from_millis(16), move || {
        // L'anneau et son texte seulement, pas les écrans entiers.
        let (tout, p) = vue.get();
        let u = unite(p.width() as f64);
        let (l, h) = ((u * 40.0) as i32, (u * 26.0) as i32);
        f.queue_draw_area(p.x() - tout.x() + (p.width() - l) / 2, p.y() - tout.y() + (p.height() - h) / 2, l, h);
        gtk::glib::ControlFlow::Continue
    });
    gtk::glib::timeout_add_local_once(Duration::from_secs(45), gtk::main_quit);
    gtk::main();
}

/// « --u » de console.css : tout suit la largeur de l'écran.
fn unite(l: f64) -> f64 { (l * 0.0108).clamp(14.0, 25.0) }

/// Le dessin, sur un écran de `l` × `h`, `t` secondes après le début. Le même
/// que la page de connexion (« .cs-anneau », console.css) : l'anneau au centre
/// exact, le texte 3,2 u sous lui. Changer l'un, c'est changer l'autre ; et
/// rester dans la zone redessinée (40 × 26 u, plus haut).
fn anneau(c: &cairo::Context, l: f64, h: f64, t: f64) {
    use std::f64::consts::{FRAC_PI_2, TAU};
    let u = unite(l);
    let (x, y, r) = (l / 2.0, h / 2.0, u * 5.5);
    // Le halo.
    let halo = cairo::RadialGradient::new(x, y, 0.0, x, y, r * 1.64);
    halo.add_color_stop_rgba(0.0, 0.545, 0.361, 0.965, 0.34);
    halo.add_color_stop_rgba(0.55, 0.133, 0.827, 0.933, 0.10);
    halo.add_color_stop_rgba(1.0, 0.133, 0.827, 0.933, 0.0);
    let _ = c.set_source(&halo);
    c.arc(x, y, r * 1.64, 0.0, TAU);
    let _ = c.fill();
    // La piste, fine, et le cœur.
    c.set_line_width(u * 0.16);
    c.set_source_rgba(1.0, 1.0, 1.0, 0.13);
    c.arc(x, y, r - u * 0.80, 0.0, TAU);
    let _ = c.stroke();
    c.set_source_rgb(0.063, 0.075, 0.110);
    c.arc(x, y, u * 4.05, 0.0, TAU);
    let _ = c.fill();
    manette(c, x, y, u * 4.0);
    // La comète : de rien au violet, puis au bleu clair, en petits arcs.
    const PAS: usize = 120;
    let tete = (t / 1.3).fract() * TAU - FRAC_PI_2;
    c.set_line_width(u * 0.42);
    for i in 0..PAS {
        let p = i as f64 / PAS as f64;
        let (rouge, vert, bleu, a) = comete(p);
        if a <= 0.0 { continue; }
        c.set_source_rgba(rouge, vert, bleu, a);
        let debut = tete + p * TAU;
        c.arc(x, y, r - u * 0.21, debut, debut + TAU / PAS as f64 + 0.004);
        let _ = c.stroke();
    }
    c.select_font_face("Inter", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
    c.set_font_size(u * 1.3);
    let texte = "Chargement de grenOS Console…";
    if let Ok(m) = c.text_extents(texte) {
        c.set_source_rgb(0.933, 0.941, 0.969);
        c.move_to(x - m.x_advance() / 2.0, y + r + u * 3.2);
        let _ = c.show_text(texte);
    }
}

/// La couleur de la comète à la place `p` du tour (0 à 1) : le « conic-gradient »
/// de « .cs-comete ».
fn comete(p: f64) -> (f64, f64, f64, f64) {
    const ARRETS: [(f64, [f64; 4]); 5] = [
        (0.12, [0.545, 0.361, 0.965, 0.0]), (0.62, [0.545, 0.361, 0.965, 0.85]),
        (0.96, [0.133, 0.827, 0.933, 1.0]), (0.995, [0.878, 0.984, 1.0, 1.0]), (1.0, [0.878, 0.984, 1.0, 0.0]),
    ];
    if p <= ARRETS[0].0 { return (0.0, 0.0, 0.0, 0.0); }
    let i = ARRETS.iter().position(|a| p <= a.0).unwrap_or(ARRETS.len() - 1);
    let ((d, a), (f, b)) = (ARRETS[i - 1], ARRETS[i]);
    let k = (p - d) / (f - d);
    let m = |j: usize| a[j] + (b[j] - a[j]) * k;
    (m(0), m(1), m(2), m(3))
}

/// L'icône « manette » de dessin.js (24 × 24), centrée, sur `cote` pixels.
fn manette(c: &cairo::Context, x: f64, y: f64, cote: f64) {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    let _ = c.save();
    c.translate(x - cote / 2.0, y - cote / 2.0);
    c.scale(cote / 24.0, cote / 24.0);
    c.set_line_width(1.8);
    c.set_line_cap(cairo::LineCap::Round);
    c.set_line_join(cairo::LineJoin::Round);
    c.set_source_rgb(0.133, 0.827, 0.933);
    c.new_path();
    c.arc(17.0, 10.0, 5.0, -FRAC_PI_2, 0.0);
    c.arc(19.0, 13.0, 3.0, 0.0, PI - 0.7297);
    c.line_to(15.0, 13.0);
    c.line_to(9.0, 13.0);
    c.arc(5.0, 13.0, 3.0, 0.7297, PI);
    c.arc(7.0, 10.0, 5.0, PI, PI + FRAC_PI_2);
    c.close_path();
    let _ = c.stroke();
    for (a, b, d, e) in [(6.0, 9.0, 10.0, 9.0), (8.0, 7.0, 8.0, 11.0)] { c.move_to(a, b); c.line_to(d, e); }
    let _ = c.stroke();
    for (a, b) in [(15.0, 9.0), (17.5, 11.0)] { c.arc(a, b, 0.9, 0.0, TAU); let _ = c.fill(); }
    let _ = c.restore();
}
