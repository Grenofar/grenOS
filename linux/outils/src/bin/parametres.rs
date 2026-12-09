//! /usr/bin/grenos-parametres — les Réglages (9 décembre : plus de Python).
//!
//! ```text
//! grenos-parametres [page]              la fenêtre (grenos-ui, page « reglages »)
//! grenos-parametres --restaurer-ecran   réapplique la disposition gardée
//!                                       (grenos-session, à l'ouverture)
//! grenos-parametres --meilleure-frequence  sort en 0 si l'écran principal
//!                                       annonce plus haut que l'actuel
//! ```
use std::os::unix::process::CommandExt;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    match a.first().map(String::as_str) {
        Some("--restaurer-ecran") => {
            let souci = outils::ecran::restaurer();
            if !souci.is_empty() {
                eprintln!("grenos-parametres : {souci}");
                std::process::exit(1);
            }
        }
        Some("--meilleure-frequence") => std::process::exit(if outils::ecran::meilleure_frequence().is_some() { 0 } else { 1 }),
        page => {
            let page = page.filter(|p| !p.starts_with('-')).map(|p| format!("reglages:{p}")).unwrap_or_else(|| "reglages".into());
            let e = std::process::Command::new("/usr/bin/grenos-ui").arg(page).exec();
            eprintln!("grenos-parametres : grenos-ui ne s'ouvre pas ({e})");
            std::process::exit(1);
        }
    }
}
