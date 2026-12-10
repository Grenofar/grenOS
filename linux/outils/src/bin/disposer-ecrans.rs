//! /usr/bin/grenos-disposer-ecrans — « Disposer les écrans » (Réglages ›
//! Écran) : arandr, puis la disposition GARDÉE (21 novembre), en Rust le
//! 10 décembre.
//!
//! En sortant d'arandr, l'état de tous les écrans (définition, fréquence,
//! place, principal) est noté, et grenos-session le remet. Et la fréquence
//! n'est plus perdue (23 novembre) : arandr applique chaque écran sans
//! `--rate`, donc à 60 Hz ; on note les fréquences AVANT arandr et on les
//! remet après, pour chaque écran resté à la même définition.
use outils::ecran;
use std::process::Command;

fn dire(t: &str) {
    let _ = Command::new("grenos-dire").arg(t).status();
}

fn main() {
    let avant = ecran::instantane();
    let _ = Command::new("arandr").args(std::env::args().skip(1)).status();
    let remis = ecran::remettre_frequences(&avant);
    ecran::noter_tout();
    if !remis.is_empty() {
        dire(&format!("ecran : frequence remise apres arandr ({})", remis.join(", ")));
    }
    dire("ecran : disposition gardee en sortant d arandr");
}
