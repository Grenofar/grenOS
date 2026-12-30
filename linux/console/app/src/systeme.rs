//! Le peu de grenos-ui dont lance.rs a besoin (dire, sortie), et deux aides
//! de la Console. Volontairement petit : la Console est un paquet à part.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Une ligne dans le journal (stderr, que la session garde).
pub fn dire(texte: &str) {
    eprintln!("grenos-console: {texte}");
}

pub fn lire(chemin: &str) -> String {
    std::fs::read_to_string(chemin).unwrap_or_default()
}

pub fn sortie(programme: &str, arguments: &[&str]) -> String {
    // Deux questions posées sans arrêt (à chaque jeu lancé, toutes les dix
    // secondes, toutes les trois secondes) : la réponse se lit dans des dossiers,
    // sans lancer `flatpak`, qui prend jusqu'à une demi-seconde sur un petit PC.
    let vite = match (programme, arguments) {
        ("flatpak", ["list", "--app", "--columns=application"]) => flatpaks_poses(),
        ("flatpak", ["ps", "--columns=application"]) => flatpaks_ouverts(),
        _ => None,
    };
    if let Some(texte) = vite { return texte; }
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

// ------------------------------------------------- Flatpak, sans le lancer

/// Les applications Flatpak installées, une par ligne. None (on demande alors à
/// `flatpak`) si une installation est rangée ailleurs.
fn flatpaks_poses() -> Option<String> {
    let ailleurs = std::fs::read_dir("/etc/flatpak/installations.d").is_ok_and(|mut d| d.next().is_some());
    if ailleurs || std::env::var_os("FLATPAK_USER_DIR").is_some() || std::env::var_os("FLATPAK_SYSTEM_DIR").is_some() { return None; }
    let donnees = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| maison().join(".local/share"));
    applications_de(&[PathBuf::from("/var/lib/flatpak/app"), donnees.join("flatpak/app")])
}

fn applications_de(dossiers: &[PathBuf]) -> Option<String> {
    let lus: Vec<_> = dossiers.iter().filter_map(|d| std::fs::read_dir(d).ok()).collect();
    if lus.is_empty() { return None; }
    // « current » désigne la version en service : sans elle, un dossier vide.
    let mut noms: Vec<String> = lus.into_iter().flatten().flatten().filter(|e| e.path().join("current/active").exists())
        .map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    noms.sort();
    noms.dedup();
    Some(noms.join("\n"))
}

/// Celles qui tournent : une fiche par bac à sable, avec le numéro du processus.
fn flatpaks_ouverts() -> Option<String> {
    ouverts_dans(&PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(".flatpak"))
}

fn ouverts_dans(dossier: &Path) -> Option<String> {
    let mut noms = vec![];
    for e in std::fs::read_dir(dossier).ok()?.flatten() {
        let lire = |f: &str| std::fs::read_to_string(e.path().join(f)).unwrap_or_default();
        let pid = lire("pid");
        if pid.trim().is_empty() || !Path::new("/proc").join(pid.trim()).exists() { continue; }
        let nom = lire("info").lines().skip_while(|l| l.trim() != "[Application]").skip(1).take_while(|l| !l.starts_with('['))
            .find_map(|l| l.strip_prefix("name=").map(|n| n.trim().to_string()));
        if let Some(n) = nom { noms.push(n); }
    }
    Some(noms.join("\n"))
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn flatpak_lu_dans_ses_dossiers() {
        let d = std::env::temp_dir().join(format!("grenos-console-essai-{}", std::process::id()));
        std::fs::create_dir_all(d.join("app/org.exemple.Jeu/current/active")).unwrap();
        std::fs::create_dir_all(d.join("app/org.exemple.Reste")).unwrap();
        assert_eq!(applications_de(&[d.join("app"), d.join("rien")]).as_deref(), Some("org.exemple.Jeu"));
        assert_eq!(applications_de(&[d.join("rien")]), None);
        for (n, pid, info) in [("1", std::process::id().to_string(), "[Application]\nname=org.exemple.Jeu\n[Instance]\nname=non\n"),
                               ("2", "999999999".into(), "[Application]\nname=org.exemple.Parti\n"), ("1-private", String::new(), "")] {
            std::fs::create_dir_all(d.join("run").join(n)).unwrap();
            std::fs::write(d.join("run").join(n).join("pid"), pid).unwrap();
            std::fs::write(d.join("run").join(n).join("info"), info).unwrap();
        }
        assert_eq!(ouverts_dans(&d.join("run")).as_deref(), Some("org.exemple.Jeu"));
        std::fs::remove_dir_all(d).unwrap();
    }
}
