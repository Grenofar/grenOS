//! /usr/lib/grenos/grenos-maj-notifier — voir src/maj_annonce.rs.
//!
//! grenos-maj-notifier             la veille de la session
//! grenos-maj-notifier --une-fois  une lecture, une notification s'il y a lieu
use outils::maj_annonce as m;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn marque() -> PathBuf {
    let dossier = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)
        // SAFETY: getuid ne fait que lire.
        .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() })));
    dossier.join(m::MARQUE)
}

/// « Installer » ouvre Mises à jour ; notify-send --action attend la réponse.
fn notifier(titre: &str, corps: &str) {
    let choix = Command::new("notify-send").args(["--app-name=grenOS", "--icon=grenos-maj", "--action=installer=Installer", "--action=plus-tard=Plus tard", titre, corps])
        .stderr(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    if choix == "installer" {
        let _ = Command::new("setsid").arg("grenos-maj").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }
}

fn passe() -> Option<&'static str> {
    let lire = |c: &str| std::fs::read_to_string(c).ok();
    m::passe_notifier(&marque(), &lire, Path::new(m::ARME).exists(), &mut notifier)
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--une-fois") {
        println!("{}", passe().unwrap_or("rien à annoncer"));
        return;
    }
    while passe().is_none() {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}
