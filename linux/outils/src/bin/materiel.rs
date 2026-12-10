//! /usr/lib/grenos/grenos-materiel — ce que les Réglages lisent du matériel,
//! pour les preuves de grenos-preuve : la MÊME fonction que la page, pas un
//! second comptage (10 décembre ; avant, du Python inline).
//!
//! ```text
//! grenos-materiel profils-alsa   le nombre de profils ALSA
//! grenos-materiel disques        « 2|sda disque dur de 2000 Go, nvme0n1 SSD de 1000 Go »
//! ```
use outils::materiel;

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("profils-alsa") => println!("{}", materiel::son_et_video().profils_alsa),
        Some("disques") => {
            let d = materiel::disques();
            let noms: Vec<String> = d.iter().map(|x| format!("{} {}", x.nom, materiel::genre_du_disque(x))).collect();
            println!("{}|{}", d.len(), noms.join(", "));
        }
        _ => {
            eprintln!("grenos-materiel profils-alsa | disques");
            std::process::exit(2);
        }
    }
}
