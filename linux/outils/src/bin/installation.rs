//! /usr/lib/grenos/grenos-installation — voir src/installation/mod.rs.

use outils::installation::{self, reel::Reel, Systeme};
use std::io::Read;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let mut s = Reel::new();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["lister"] => match installation::lister(&mut s) {
            Ok(v) => {
                println!("{v}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::from(1)
            }
        },
        ["calculer"] => {
            let mut texte = String::new();
            let _ = std::io::stdin().read_to_string(&mut texte);
            let entree = serde_json::from_str(&texte).unwrap_or(serde_json::Value::Null);
            println!("{}", installation::calculer_tous(&entree));
            ExitCode::SUCCESS
        }
        ["installer"] => {
            // Une erreur imprévue se dit aussi, à l'écran comme au journal.
            std::panic::set_hook(Box::new(|info| {
                let quoi = info.payload().downcast_ref::<&str>().map(|s| s.to_string())
                    .or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
                println!("ERREUR imprévu : {quoi}");
                Reel::new().noter(&format!("IMPREVU {quoi} ({:?})", info.location()));
            }));
            // SAFETY: ignorer deux signaux ne touche qu'à ce processus. La
            // fenêtre peut se fermer : l'installation va au bout.
            unsafe {
                libc::signal(libc::SIGHUP, libc::SIG_IGN);
                libc::signal(libc::SIGPIPE, libc::SIG_IGN);
                // pkexec et sudo laissent passer celui de la session.
                libc::umask(0o022);
            }
            let mut texte = String::new();
            let resultat = std::io::stdin().read_to_string(&mut texte).ok()
                .and_then(|_| serde_json::from_str::<serde_json::Value>(&texte).ok())
                .filter(serde_json::Value::is_object)
                .ok_or_else(|| installation::Arret("plan illisible : rien n'a été touché".into()))
                .and_then(|plan| installation::installer(&mut s, &plan));
            match resultat {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    s.annoncer(&format!("ERREUR {e}"));
                    s.noter(&format!("ARRET {e}"));
                    ExitCode::from(1)
                }
            }
        }
        _ => {
            eprintln!("grenos-installation lister | installer < plan.json");
            ExitCode::from(2)
        }
    }
}
