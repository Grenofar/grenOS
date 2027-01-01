//! /usr/lib/grenos/grenos-grenlink — GrenLink côté PC (16 décembre).
//!
//!     grenos-grenlink                  le service (lancé par grenos-session)
//!     grenos-grenlink etat             l'état, en JSON, pour la fenêtre
//!     grenos-grenlink code             un nouveau code d'appairage
//!     grenos-grenlink regler CLE VAL   actif|tous|claude|claude_mode|reveil|oublier
//!
//! Le travail est dans outils::grenlink.

use outils::grenlink;
use serde_json::json;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None | Some("servir") => {
            let etat = match grenlink::Etat::preparer() {
                Ok(e) => e,
                Err(e) => {
                    eprintln!("grenlink : certificat impossible : {e}");
                    std::process::exit(1);
                }
            };
            if let Err(e) = grenlink::servir(etat) {
                eprintln!("grenlink : le port {} est pris : {e}", grenlink::PORT);
                std::process::exit(1);
            }
        }
        Some("etat") => println!("{}", grenlink::etat_fenetre()),
        Some("code") => {
            // Vouloir un code, c'est vouloir appairer : GrenLink s'allume avec.
            if let Err(e) = grenlink::regler("actif", "oui") {
                println!("{}", json!({"ok": false, "erreur": e}));
                std::process::exit(1);
            }
            let c = grenlink::reglages::nouveau_code();
            println!("{}", json!({"code": c.code, "reste": grenlink::reglages::DUREE_CODE}));
        }
        Some("regler") if args.len() == 3 => match grenlink::regler(&args[1], &args[2]) {
            Ok(()) => println!("{}", json!({"ok": true})),
            Err(e) => {
                println!("{}", json!({"ok": false, "erreur": e}));
                std::process::exit(1);
            }
        },
        _ => {
            eprintln!("usage : grenos-grenlink [etat | code | regler CLE VALEUR]");
            std::process::exit(2);
        }
    }
}
