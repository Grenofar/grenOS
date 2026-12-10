//! /usr/bin/grenos-navigateur — le navigateur principal choisi dans Réglages ›
//! Compte (23 novembre), pour les programmes qui demandent « $BROWSER »
//! plutôt que xdg-open. Sans choix, x-www-browser, puis Firefox.
//!
//!     grenos-navigateur [adresse…]
fn main() {
    let adresses: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(outils::navigateur::ouvrir(&adresses));
}
