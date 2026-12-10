//! /usr/lib/grenos/grenos-maj-nouveautes — voir src/maj_annonce.rs.
use outils::maj_annonce as m;
use std::path::Path;

fn main() {
    if let Some(n) = m::passe_nouveautes(Path::new(m::SOURCES), Path::new(m::INSTALLEES), Path::new(m::SORTIE), &mut m::telecharger) {
        eprintln!("grenos: maj-nouveautes : {n} nouveauté(s) à venir");
    }
    // Toujours 0 : la vérification des mises à jour ne tombe pas pour autant.
}
