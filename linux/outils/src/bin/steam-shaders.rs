//! /usr/lib/grenos/grenos-steam-shaders — voir src/steam/shaders.rs.
use outils::steam::{self, shaders};

fn main() {
    let (steam, etat) = (steam::maison().join(steam::STEAM), steam::maison().join(shaders::ETAT));
    let mut passe = || shaders::passe(&steam, &etat, &mut steam::steam_tourne);
    if std::env::args().nth(1).as_deref() == Some("--une-fois") {
        std::process::exit(steam::une_fois("steam shaders", passe));
    }
    steam::veiller("steam shaders", &mut passe, false);
}
