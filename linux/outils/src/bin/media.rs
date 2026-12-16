//! /usr/lib/grenos/grenos-media — les touches multimédia (voir src/media.rs).
//!
//!   grenos-media volume plus|moins|muet|micro-muet
//!   grenos-media lecture|pause|suivant|precedent|stop
//!
//! Lancé par openbox à chaque appui : court, et rend toujours 0.
use outils::media::{self, Action, Etat};
use std::process::Command;
use zbus::blocking::Connection;
use zbus::zvariant::OwnedValue;

/// Le lecteur qu'on vient de mettre en pause : la touche suivante le reprend.
fn fichier_dernier() -> Option<std::path::PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(|d| std::path::Path::new(&d).join("grenos-media-dernier"))
}

fn etat(c: &Connection, nom: &str) -> Etat {
    let reponse = c.call_method(
        Some(nom),
        "/org/mpris/MediaPlayer2",
        Some("org.freedesktop.DBus.Properties"),
        "Get",
        &("org.mpris.MediaPlayer2.Player", "PlaybackStatus"),
    );
    reponse
        .ok()
        .and_then(|m| m.body().deserialize::<OwnedValue>().ok())
        .and_then(|v| String::try_from(v).ok())
        .map(|s| Etat::depuis(&s))
        .unwrap_or(Etat::Arret)
}

fn lecture(action: Action) {
    let Ok(c) = Connection::session() else { return };
    let noms: Vec<String> = c
        .call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "ListNames", &())
        .ok()
        .and_then(|m| m.body().deserialize::<Vec<String>>().ok())
        .unwrap_or_default();
    let lecteurs: Vec<(String, Etat)> = media::lecteurs(noms.iter().map(String::as_str))
        .into_iter()
        .map(|n| {
            let e = etat(&c, &n);
            (n, e)
        })
        .collect();
    let chemin = fichier_dernier();
    let dernier = chemin.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
    for (nom, methode) in media::choisir(&lecteurs, action, dernier.as_deref().map(str::trim)) {
        let _ = c.call_method(Some(nom.as_str()), "/org/mpris/MediaPlayer2", Some("org.mpris.MediaPlayer2.Player"), methode, &());
        if methode == "Pause" {
            if let Some(f) = &chemin {
                let _ = std::fs::write(f, &nom);
            }
        }
    }
}

fn wpctl(arguments: &[&str]) {
    let _ = Command::new("wpctl").args(arguments).status();
}

/// La pastille du volume (linux/natif, grenos-apercu-volume), posée à côté
/// de ce programme : elle lit le volume que wpctl vient de régler. Lancée
/// sans l'attendre — un appui de plus pendant qu'elle est là la fait relire.
fn montrer_le_volume() {
    let a_cote = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("grenos-apercu-volume")));
    let chemin = a_cote.filter(|c| c.exists()).unwrap_or_else(|| "/usr/lib/grenos/grenos-apercu-volume".into());
    let _ = Command::new(chemin).spawn();
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["volume", mot] => {
            if let Some(a) = media::volume(mot) {
                wpctl(&a);
                if matches!(*mot, "plus" | "moins") {
                    wpctl(&["set-mute", "@DEFAULT_AUDIO_SINK@", "0"]);
                }
                if *mot != "micro-muet" {
                    montrer_le_volume();
                }
            }
        }
        [mot] => {
            if let Some(action) = Action::depuis(mot) {
                lecture(action);
            }
        }
        _ => eprintln!("grenos-media volume plus|moins|muet|micro-muet, ou lecture|pause|suivant|precedent|stop"),
    }
}
