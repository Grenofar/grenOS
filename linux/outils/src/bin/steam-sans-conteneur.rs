//! /usr/lib/grenos/grenos-steam-sans-conteneur — les options de lancement que
//! grenOS pose dans Steam, une fois par compte : BeamNG.drive
//! (src/steam/sans_conteneur.rs) et l'éditeur de s&box (src/steam/sbox.rs).
use outils::steam::{self, sans_conteneur, sbox};

fn main() {
    let maison = steam::maison();
    let steam = maison.join(steam::STEAM);
    let (beamng, editeur) = (maison.join(sans_conteneur::ETAT), maison.join(sbox::ETAT));
    // Les deux sont essayés, même si l'un échoue ; fini quand les deux le sont.
    let mut passe = || {
        let a = sans_conteneur::passe(&steam, &beamng, &mut steam::steam_tourne);
        let b = sbox::passe(&steam, &editeur, &mut steam::steam_tourne);
        Ok(a?.and(b?))
    };
    if std::env::args().nth(1).as_deref() == Some("--une-fois") {
        std::process::exit(steam::une_fois("steam sans conteneur", passe));
    }
    steam::veiller("steam sans conteneur", &mut passe, false);
}
