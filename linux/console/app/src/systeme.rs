//! Le peu de grenos-ui dont lance.rs a besoin (dire, sortie), et deux aides
//! de la Console. Volontairement petit : la Console est un paquet à part.

use std::path::PathBuf;
use std::process::{Command, Stdio};

/// Une ligne dans le journal (stderr, que la session garde).
pub fn dire(texte: &str) {
    eprintln!("grenos-console: {texte}");
}

pub fn lire(chemin: &str) -> String {
    std::fs::read_to_string(chemin).unwrap_or_default()
}

pub fn sortie(programme: &str, arguments: &[&str]) -> String {
    Command::new(programme)
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .map(|s| String::from_utf8_lossy(&s.stdout).into_owned())
        .unwrap_or_default()
}

pub fn reussit(programme: &str, arguments: &[&str]) -> bool {
    Command::new(programme)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// sudo quand il ne demande rien, pkexec sinon — la règle de grenos-ui.
pub fn privilegie() -> Vec<String> {
    if reussit("sudo", &["-n", "true"]) {
        vec!["sudo".into(), "-n".into()]
    } else {
        vec!["pkexec".into()]
    }
}

pub fn maison() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/root".into()))
}
