//! Le chargement, entre la connexion et la Console : un fond sombre et une
//! roue, tout de suite (GTK seul, sans moteur web). Il couvre tous les écrans
//! tant que la Console n'a pas dessiné sa page, puis elle l'arrête
//! (console::console_prete). Jamais plus de 45 secondes.

use gtk::prelude::*;
use std::time::{Duration, Instant};

pub fn ouvrir() {
    if gtk::init().is_err() { return; }
    let Some(ecran) = gtk::gdk::Display::default() else { return };
    let debut = Instant::now();
    for i in 0..ecran.n_monitors() {
        let Some(m) = ecran.monitor(i) else { continue };
        let z = m.geometry();
        // Hors du gestionnaire de fenêtres : il n'est pas encore là.
        let f = gtk::Window::new(gtk::WindowType::Popup);
        f.set_app_paintable(true);
        f.set_accept_focus(false);
        f.set_default_size(z.width(), z.height());
        f.move_(z.x(), z.y());
        let principal = m.is_primary() || ecran.n_monitors() == 1 || (i == 0 && ecran.primary_monitor().is_none());
        f.connect_draw(move |f, c| {
            let (l, h) = (f.allocated_width() as f64, f.allocated_height() as f64);
            c.set_source_rgb(0.02, 0.024, 0.039);
            let _ = c.paint();
            if principal { roue(c, l, h, debut.elapsed().as_secs_f64()); }
            gtk::glib::Propagation::Stop
        });
        f.show_all();
        if principal {
            gtk::glib::timeout_add_local(Duration::from_millis(16), move || { f.queue_draw(); gtk::glib::ControlFlow::Continue });
        }
    }
    gtk::glib::timeout_add_local_once(Duration::from_secs(45), gtk::main_quit);
    gtk::main();
}

/// La même roue que celle de la page (« .roue », console.css).
fn roue(c: &gtk::cairo::Context, l: f64, h: f64, t: f64) {
    let u = (l * 0.0108).clamp(14.0, 25.0);
    let (x, y, r, e) = (l / 2.0, h / 2.0, u * 1.7, u * 0.35);
    c.set_line_width(e);
    c.set_source_rgba(1.0, 1.0, 1.0, 0.12);
    c.arc(x, y, r - e / 2.0, 0.0, std::f64::consts::TAU);
    let _ = c.stroke();
    let a = t * std::f64::consts::TAU;
    c.set_source_rgb(0.133, 0.827, 0.933);
    c.arc(x, y, r - e / 2.0, a, a + std::f64::consts::FRAC_PI_2);
    let _ = c.stroke();
    c.select_font_face("Inter", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Bold);
    c.set_font_size(u * 1.3);
    let texte = "Chargement de grenOS Console…";
    if let Ok(m) = c.text_extents(texte) {
        c.set_source_rgb(0.933, 0.941, 0.969);
        c.move_to(x - m.width() / 2.0, y + r + u * 2.4);
        let _ = c.show_text(texte);
    }
}
