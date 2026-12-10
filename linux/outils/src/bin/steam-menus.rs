//! /usr/lib/grenos/grenos-steam-menus — voir src/steam/menus.rs.
use outils::steam::{self, menus};

fn main() {
    let m = steam::maison();
    let (steam, etat, avant) = (m.join(steam::STEAM), m.join(menus::ETAT), m.join(menus::AVANT));
    let mut passe = || menus::passe(&steam, &etat, &avant, &mut steam::steam_tourne);
    if std::env::args().nth(1).as_deref() == Some("--une-fois") {
        std::process::exit(steam::une_fois("steam menus", passe));
    }
    steam::veiller("steam menus", &mut passe, false);
}
