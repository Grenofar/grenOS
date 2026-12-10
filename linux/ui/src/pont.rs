//! Le pont entre les pages et ce que la machine sait d'elle-même.
//!
//! Jusqu'au 9 décembre, chaque appel lançait `python3 pont.py`. Depuis,
//! c'est le même code en Rust, dans linux/outils (src/pont.rs), appelé
//! directement : mêmes fonctions, mêmes réponses JSON, plus aucun processus.
//! Une panique dans une fonction ne fait pas tomber la fenêtre : elle se dit
//! comme une erreur, comme le faisait le pont Python.

use serde_json::Value;
use std::panic::{catch_unwind, AssertUnwindSafe};

fn garder<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|p| {
        let quoi = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_default();
        Err(format!("le pont est tombé : {quoi}"))
    })
}

/// Une réponse, une seule.
pub fn appeler(fonction: &str, arguments: Value) -> Result<Value, String> {
    garder(|| outils::pont::appeler(fonction, &arguments))
}

/// Une fonction qui rapporte au fil de l'eau : `rappel` reçoit chaque ligne,
/// la dernière porte `"fin": true`.
pub fn suivre(fonction: &str, arguments: Value, mut rappel: impl FnMut(Value)) -> Result<(), String> {
    garder(|| outils::pont::suivre(fonction, &arguments, &mut rappel))
}
