//! Les programmes de grenOS sans fenêtre (9 décembre) : ce qui était en
//! Python, réécrit en Rust. Chaque programme est un `src/bin/*.rs` court ; le
//! travail est ici, dans un module par programme, pour que `cargo test` les
//! essaie sans rien lancer de vrai.

pub mod alt_codes;
pub mod cles_acces;
pub mod hybride;
pub mod commun;
pub mod ecran;
pub mod epic;
pub mod gren;
pub mod grenget;
pub mod grenlink;
pub mod grenshell;
pub mod installation;
pub mod installer_choix;
pub mod jeux;
pub mod maj_annonce;
pub mod materiel;
pub mod media;
pub mod navigateur;
pub mod pont;
pub mod premier;
pub mod reglages;
pub mod sante;
pub mod sauvegarde;
pub mod sober;
pub mod steam;
pub mod trousseau;
pub mod video;
