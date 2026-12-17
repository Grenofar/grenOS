//! grenos-apercu-volume : l'aperçu du volume, comme sous Windows 11
//! (16 décembre). Grenofar : « fais qu'on voie un petit aperçu temporaire du
//! son actuellement, comme sur Windows ».
//!
//! grenos-media le lance à chaque touche de volume (casque, clavier). Une
//! pastille en bas au centre de l'écran principal, au-dessus de la barre :
//! l'icône du son, une jauge et le nombre. Elle part seule 1,6 s après le
//! dernier appui, et le programme avec elle : rien ne reste en mémoire.
//!
//! UNE SEULE pastille : la première tient une prise Unix abstraite ; les
//! suivantes (on garde la touche appuyée : dix appuis par seconde) lui disent
//! « relis » et s'en vont aussitôt, sans ouvrir GTK.
//!
//! Une fenêtre « popup » (override-redirect) : openbox ne la gère pas, elle
//! ne prend jamais le focus et passe devant tout, un jeu en plein écran
//! compris — sans le faire réduire.

use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, glib};

use natif::{classe, dire};

const LARGEUR: i32 = 260;
const HAUTEUR: i32 = 52;
/// Combien de temps la pastille reste après le dernier appui.
const DUREE: Duration = Duration::from_millis(1600);

const STYLE: &str = r#"
#apercu-volume {
    background-color: @fond-haut;
    border: 1px solid @bord-clair;
    border-radius: 14px;
}
#apercu-volume .nombre {
    font-size: 15px;
    font-weight: 600;
    min-width: 30px;
}
#apercu-volume levelbar trough {
    min-height: 4px;
    border-radius: 2px;
    background-color: @bord-clair;
    border: none;
    padding: 0;
}
#apercu-volume levelbar block.filled {
    border-radius: 2px;
    background-color: @accent;
    border: none;
}
#apercu-volume levelbar block.empty {
    background-color: transparent;
    border: none;
}
#apercu-volume.muet levelbar block.filled {
    background-color: @texte-faible;
}
"#;

/// `wpctl get-volume` : « Volume: 0.45 » ou « Volume: 0.45 [MUTED] ».
/// Rend le pourcentage (arrondi) et l'état muet.
fn lire_wpctl(texte: &str) -> Option<(u32, bool)> {
    let valeur: f64 = texte.trim().strip_prefix("Volume:")?.split_whitespace().next()?.parse().ok()?;
    Some(((valeur * 100.0).round().max(0.0) as u32, texte.contains("[MUTED]")))
}

fn volume() -> (u32, bool) {
    Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .output()
        .ok()
        .and_then(|o| lire_wpctl(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or((0, false))
}

/// L'icône du son selon le niveau, les mêmes que la barre et son panneau.
fn icone(pour_cent: u32, muet: bool) -> &'static str {
    if muet || pour_cent == 0 {
        "grenos-son-muet"
    } else if pour_cent < 45 {
        "grenos-son-faible"
    } else {
        "grenos-son"
    }
}

/// La prise, propre à la personne (deux sessions, deux pastilles).
fn adresse() -> Option<SocketAddr> {
    let uid = unsafe { libc::getuid() };
    SocketAddr::from_abstract_name(format!("grenos-apercu-volume-{uid}")).ok()
}

struct Apercu {
    fenetre: gtk::Window,
    image: gtk::Image,
    jauge: gtk::LevelBar,
    nombre: gtk::Label,
    depart: RefCell<Option<glib::SourceId>>,
    dernier: Cell<Option<(u32, bool)>>,
}

impl Apercu {
    fn nouveau() -> Rc<Apercu> {
        let fenetre = gtk::Window::new(gtk::WindowType::Popup);
        fenetre.set_widget_name("apercu-volume");
        fenetre.set_type_hint(gdk::WindowTypeHint::Notification);
        fenetre.set_accept_focus(false);
        fenetre.set_size_request(LARGEUR, HAUTEUR);
        let ligne = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        ligne.set_margin_start(18);
        ligne.set_margin_end(18);
        let image = gtk::Image::new();
        let jauge = gtk::LevelBar::for_interval(0.0, 100.0);
        jauge.set_valign(gtk::Align::Center);
        // Sans les paliers « low/high/full » de GTK : une seule couleur.
        for palier in ["low", "high", "full"] {
            jauge.remove_offset_value(Some(palier));
        }
        let nombre = gtk::Label::new(None);
        nombre.set_xalign(1.0);
        classe(&nombre, "nombre");
        ligne.pack_start(&image, false, false, 0);
        ligne.pack_start(&jauge, true, true, 0);
        ligne.pack_start(&nombre, false, false, 0);
        fenetre.add(&ligne);
        natif::arrondir(&fenetre);
        Rc::new(Apercu { fenetre, image, jauge, nombre, depart: RefCell::new(None), dernier: Cell::new(None) })
    }

    /// Relit le volume, se montre, et repart dans 1,6 s.
    fn montrer(self: &Rc<Self>) {
        let (v, muet) = volume();
        if self.dernier.replace(Some((v, muet))) != Some((v, muet)) {
            self.image.set_from_icon_name(Some(&natif::theme::icone_du_moment(icone(v, muet))), gtk::IconSize::LargeToolbar);
            self.jauge.set_value(v.min(100) as f64);
            self.nombre.set_text(&v.to_string());
            let style = self.fenetre.style_context();
            if muet {
                style.add_class("muet");
            } else {
                style.remove_class("muet");
            }
        }
        if !self.fenetre.is_visible() {
            // Au centre de l'écran principal, juste au-dessus de la barre.
            let (ox, oy, l, h) = natif::ecran_principal();
            self.fenetre.move_(ox + (l - LARGEUR) / 2, oy + h - natif::bande_basse() - HAUTEUR - 12);
            self.fenetre.show_all();
            dire(&format!("apercu du volume : {v}%{}", if muet { ", muet" } else { "" }));
        }
        if let Some(id) = self.depart.borrow_mut().take() {
            id.remove();
        }
        let a = self.clone();
        *self.depart.borrow_mut() = Some(glib::timeout_add_local_once(DUREE, move || {
            a.depart.borrow_mut().take();
            a.fenetre.hide();
            gtk::main_quit();
        }));
    }
}

fn main() {
    let Some(adresse) = adresse() else { return };
    let ecoute = match UnixListener::bind_addr(&adresse) {
        Ok(e) => e,
        Err(_) => {
            // Une pastille est déjà là : elle relit le volume.
            if let Ok(mut prise) = UnixStream::connect_addr(&adresse) {
                let _ = prise.write_all(b"1");
            }
            return;
        }
    };
    let _ = ecoute.set_nonblocking(true);
    if gtk::init().is_err() {
        return;
    }
    natif::nommer("grenos-apercu-volume");
    let _style = natif::Style::poser(STYLE);
    let apercu = Apercu::nouveau();
    apercu.montrer();
    let a = apercu.clone();
    glib::timeout_add_local(Duration::from_millis(40), move || {
        let mut relire = false;
        while let Ok((mut prise, _)) = ecoute.accept() {
            let _ = prise.set_read_timeout(Some(Duration::from_millis(50)));
            let _ = prise.read(&mut [0u8; 8]);
            relire = true;
        }
        if relire {
            a.montrer();
        }
        glib::ControlFlow::Continue
    });
    gtk::main();
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn le_volume_lu_dans_wpctl() {
        assert_eq!(lire_wpctl("Volume: 0.45\n"), Some((45, false)));
        assert_eq!(lire_wpctl("Volume: 1.00 [MUTED]\n"), Some((100, true)));
        assert_eq!(lire_wpctl("Volume: 0.335"), Some((34, false)));
        assert_eq!(lire_wpctl(""), None);
        assert_eq!(lire_wpctl("Volume: abc"), None);
    }

    #[test]
    fn l_icone_suit_le_niveau() {
        assert_eq!(icone(80, false), "grenos-son");
        assert_eq!(icone(20, false), "grenos-son-faible");
        assert_eq!(icone(0, false), "grenos-son-muet");
        assert_eq!(icone(80, true), "grenos-son-muet");
    }
}
