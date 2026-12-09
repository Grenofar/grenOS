//! /usr/lib/grenos/grenos-installer-choix — voir src/installer_choix.rs.
use outils::installer_choix::{self as ic, dire};

fn main() {
    let noms: Vec<String> = std::env::args().skip(1).flat_map(|m| m.split(',').map(|n| n.trim().to_string()).collect::<Vec<_>>()).filter(|n| !n.is_empty()).collect();
    if noms.is_empty() {
        dire("aucune application nommee — rien a faire");
        return;
    }
    dire(&format!("{} application(s) demandee(s) : {}", noms.len(), noms.join(", ")));
    let catalogue = ic::fiches(&outils::commun::lire(ic::CATALOGUE));
    let debut = std::time::Instant::now();
    let (poses, manquees) = ic::installer(&noms, &catalogue, &mut ic::lancer, &mut || debut.elapsed().as_secs_f64(), ic::BUDGET);
    dire(&format!("{poses} posee(s), {manquees} manquee(s)"));
    // TOUJOURS 0 : une application manquante n'empêche jamais le bureau de s'ouvrir.
}
