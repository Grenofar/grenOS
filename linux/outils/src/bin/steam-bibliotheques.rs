//! /usr/lib/grenos/grenos-steam-bibliotheques — voir src/steam/bibliotheques.rs.
//!
//! grenos-steam-bibliotheques             le veilleur (grenos-session)
//! grenos-steam-bibliotheques --une-fois  une passe, puis s'arrête
use outils::steam::{self, bibliotheques};
use std::path::Path;

fn main() {
    let (steam, etat) = (steam::maison().join(steam::STEAM), steam::maison().join(bibliotheques::ETAT));
    // SAFETY: getuid ne fait que lire.
    let uid = unsafe { libc::getuid() };
    let racines = [Path::new("/mnt")];
    if std::env::args().nth(1).as_deref() == Some("--une-fois") {
        for b in bibliotheques::passe(&steam, &racines, &etat, &mut steam::steam_tourne, uid) {
            println!("{b}");
        }
        return;
    }
    loop {
        bibliotheques::passe(&steam, &racines, &etat, &mut steam::steam_tourne, uid);
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
}
