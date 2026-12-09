//! /usr/lib/grenos/grenos-steam-sans-conteneur — voir src/steam/sans_conteneur.rs.
use outils::steam::{self, sans_conteneur};

fn main() {
    let (steam, etat) = (steam::maison().join(steam::STEAM), steam::maison().join(sans_conteneur::ETAT));
    let mut passe = || sans_conteneur::passe(&steam, &etat, &mut steam::steam_tourne);
    if std::env::args().nth(1).as_deref() == Some("--une-fois") {
        std::process::exit(steam::une_fois("steam sans conteneur", passe));
    }
    steam::veiller("steam sans conteneur", &mut passe, false);
}
