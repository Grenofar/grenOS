//! Ce que tout le monde partage : la langue, les couleurs, lancer un programme.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const BLEU: &str = "96;165;250";
pub const VIOLET: &str = "167;139;250";
pub const GRIS: &str = "148;161;186";
pub const VERT: &str = "43;196;138";
pub const ROUGE: &str = "239;77;94";
pub const BLANC: &str = "238;242;250";

/// Le dossier des réglages du serveur (clés autorisées, langue, mode).
pub fn dossier_serveur() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into())).join("grenserveur")
    } else {
        "/etc/grenos-serveur".into()
    }
}

pub fn maison() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_else(|| "/".into())
}

pub fn lire(chemin: impl AsRef<Path>) -> String {
    std::fs::read(chemin).map(|o| String::from_utf8_lossy(&o).into_owned()).unwrap_or_default()
}

/// Écrit un fichier d'un coup : à côté, puis renommé. Une coupure au milieu
/// ne laisse jamais un fichier à moitié écrit (la liste des serveurs, les
/// clés autorisées).
pub fn ecrire(chemin: impl AsRef<Path>, texte: &str, prive: bool) -> std::io::Result<()> {
    use std::io::Write;
    let chemin = chemin.as_ref();
    if let Some(d) = chemin.parent() {
        std::fs::create_dir_all(d)?;
    }
    let provisoire = chemin.with_extension(format!("{}.tmp", std::process::id()));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(if prive { 0o600 } else { 0o644 });
    }
    #[cfg(not(unix))]
    let _ = prive;
    let mut f = o.open(&provisoire)?;
    f.write_all(texte.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&provisoire, chemin)
}

/// Ce programme a-t-il les droits d'administrateur de Windows ?
#[cfg(windows)]
pub fn administrateur() -> bool {
    // SAFETY: pas d'argument, ne lit que notre propre jeton.
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

pub fn francais() -> bool {
    static FR: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FR.get_or_init(|| {
        for f in [maison().join(".config/grenos/langue"), dossier_serveur().join("langue")] {
            match lire(f).trim() {
                "fr" => return true,
                "en" => return false,
                _ => {}
            }
        }
        cfg!(windows) || std::env::var("LANG").unwrap_or_default().starts_with("fr")
    })
}

pub fn t<'a>(en: &'a str, fr: &'a str) -> &'a str {
    if francais() { fr } else { en }
}

fn couleurs() -> bool {
    use std::io::IsTerminal;
    static C: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *C.get_or_init(|| std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none())
}

/// La console de tty1 ne connaît que seize couleurs : le bleu clair 24 bits y
/// devient un gris quelconque. On lui parle avec les siennes.
fn seize(rvb: &str) -> &'static str {
    match rvb {
        BLEU => "94",
        VIOLET => "95",
        VERT => "92",
        ROUGE => "91",
        BLANC => "97",
        _ => "37",
    }
}

pub fn c(rvb: &str, texte: &str) -> String {
    if !couleurs() {
        return texte.into();
    }
    if std::env::var("TERM").is_ok_and(|t| t == "linux" || t.starts_with("vt")) {
        return format!("\x1b[{}m{texte}\x1b[0m", seize(rvb));
    }
    format!("\x1b[38;2;{rvb}m{texte}\x1b[0m")
}

pub fn titre(texte: &str) {
    println!("{}{}", c(VIOLET, "● "), c(BLANC, texte));
}

pub fn ligne(etiquette: &str, valeur: &str) {
    println!("  {} {valeur}", c(GRIS, &ljust(etiquette, 13)));
}

pub fn ok(texte: &str) {
    println!("{}{texte}", c(VERT, "✓ "));
}

pub fn non(texte: &str) {
    eprintln!("{}{texte}", c(ROUGE, "✗ "));
}

pub fn ljust(t: &str, n: usize) -> String {
    let l = t.chars().count();
    if l >= n { t.into() } else { format!("{t}{}", " ".repeat(n - l)) }
}

pub fn jauge(part: f64) -> String {
    let part = part.clamp(0.0, 1.0);
    let plein = (part * 24.0).round() as usize;
    format!("{}{}", c(if part > 0.88 { ROUGE } else { BLEU }, &"━".repeat(plein)), c("44;61;96", &"━".repeat(24 - plein)))
}

/// « 1,5 Go », « 340 Mo » ; en anglais « 1.5 GB ».
pub fn taille(octets: u64) -> String {
    let (v, u) = match octets {
        o if o >= 1 << 30 => (o as f64 / (1u64 << 30) as f64, t("GB", "Go")),
        o if o >= 1 << 20 => (o as f64 / (1u64 << 20) as f64, t("MB", "Mo")),
        o => (o as f64 / 1024.0, t("KB", "Ko")),
    };
    let s = if v < 10.0 && octets >= 1 << 30 { format!("{v:.1}") } else { format!("{v:.0}") };
    format!("{} {u}", if francais() { s.replace('.', ",") } else { s })
}

/// Un outil de Windows (« powershell.exe », « icacls ») par son chemin complet.
///
/// 26 décembre. Lancé par son seul nom, Windows le cherche D'ABORD dans le
/// dossier du programme : pour GrenServeurs.exe, c'est Téléchargements. Un site
/// peut y faire déposer un faux « powershell.exe », et la fenêtre tourne en
/// administrateur quand ce PC devient un serveur. Un nom qui n'est pas dans
/// Windows (ssh, un programme à nous) reste tel quel.
#[cfg_attr(not(windows), allow(dead_code))]
fn outil_de_windows(nom: &str, racine: &Path) -> Option<PathBuf> {
    if nom.contains(['/', '\\', ':']) {
        return None;
    }
    let fichier = if nom.to_ascii_lowercase().ends_with(".exe") { nom.to_string() } else { format!("{nom}.exe") };
    let s = racine.join("System32");
    [s.join("WindowsPowerShell").join("v1.0").join(&fichier), s.join(&fichier), racine.join(&fichier)].into_iter().find(|p| p.is_file())
}

/// Un programme, sans fenêtre noire qui clignote sous Windows.
pub fn programme(nom: &str) -> Command {
    #[cfg(windows)]
    let nom = &std::env::var_os("SystemRoot").and_then(|r| outil_de_windows(nom, Path::new(&r))).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| nom.to_string());
    #[allow(unused_mut)]
    let mut k = Command::new(nom);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        k.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    k
}

/// (réussi, sortie). Jamais de panique : un programme absent rend (false, "").
pub fn sortie(nom: &str, args: &[&str]) -> (bool, String) {
    programme(nom).args(args).env("LC_ALL", "C.UTF-8").stdin(Stdio::null()).stderr(Stdio::null()).output()
        .map(|o| (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned()))
        .unwrap_or((false, String::new()))
}

pub fn reussit(nom: &str, args: &[&str]) -> bool {
    programme(nom).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Lance en laissant l'écran à la commande ; rend son code.
pub fn lancer(nom: &str, args: &[&str]) -> i32 {
    Command::new(nom).args(args).status().map(|s| s.code().unwrap_or(1)).unwrap_or(127)
}

pub fn powershell(script: &str) -> (bool, String) {
    let entete = "[Console]::OutputEncoding=[Text.Encoding]::UTF8;$ProgressPreference='SilentlyContinue';$ErrorActionPreference='Stop';";
    sortie("powershell.exe", &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &format!("{entete}{script}")])
}

pub fn nom_machine() -> String {
    #[cfg(windows)]
    let n = std::env::var("COMPUTERNAME").unwrap_or_default();
    #[cfg(unix)]
    let n = lire("/proc/sys/kernel/hostname");
    nom_propre(&n).unwrap_or_else(|| "serveur".into())
}

/// Un nom affiché et tapé dans des commandes : lettres, chiffres, « - _ . ».
pub fn nom_propre(n: &str) -> Option<String> {
    let s: String = n.trim().chars().map(|x| if x == ' ' { '-' } else { x }).filter(|x| x.is_alphanumeric() || "-_.".contains(*x)).take(40).collect();
    let s = s.trim_matches(|x| "-.".contains(x)).to_string();
    (!s.is_empty()).then_some(s)
}

#[cfg(unix)]
pub fn racine() -> bool {
    // SAFETY: geteuid ne fait que lire.
    unsafe { libc::geteuid() == 0 }
}

/// L'identifiant Windows de ce compte (S-1-5-21-…) : le même dans toutes les
/// langues, avec une espace dans le nom ou un compte Microsoft.
#[cfg(windows)]
pub fn mon_sid() -> Option<String> {
    let (_, s) = sortie("whoami", &["/user", "/fo", "csv", "/nh"]);
    s.trim().rsplit('"').nth(1).filter(|x| x.starts_with("S-1-")).map(String::from)
}

#[cfg(windows)]
pub fn racine() -> bool {
    // SAFETY: ne fait que lire le jeton du processus.
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

/// grenOS Serveur (l'OS), par opposition à un grenOS ou un Windows qui s'est
/// fait serveur.
pub fn est_os_serveur() -> bool {
    dossier_serveur().join("os").exists()
}

pub fn conteneur() -> bool {
    Path::new("/.dockerenv").exists() || Path::new("/run/.containerenv").exists() || std::env::var_os("GRENOS_CONTENEUR").is_some()
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn les_noms() {
        assert_eq!(nom_propre(" salon \n").as_deref(), Some("salon"));
        assert_eq!(nom_propre("PC de Lea").as_deref(), Some("PC-de-Lea"));
        assert_eq!(nom_propre("-oProxyCommand=x;rm").as_deref(), Some("oProxyCommandxrm"));
        assert_eq!(nom_propre("../.."), None);
    }

    #[test]
    fn les_outils_de_windows_ont_leur_chemin() {
        let d = std::env::temp_dir().join(format!("grenserveur-windows-{}", std::process::id()));
        let s = d.join("System32");
        std::fs::create_dir_all(s.join("WindowsPowerShell/v1.0")).unwrap();
        for f in ["WindowsPowerShell/v1.0/powershell.exe", "icacls.exe"] {
            std::fs::write(s.join(f), "").unwrap();
        }
        std::fs::write(d.join("explorer.exe"), "").unwrap();
        assert_eq!(outil_de_windows("powershell.exe", &d), Some(s.join("WindowsPowerShell").join("v1.0").join("powershell.exe")));
        assert_eq!(outil_de_windows("icacls", &d), Some(s.join("icacls.exe")));
        assert_eq!(outil_de_windows("explorer.exe", &d), Some(d.join("explorer.exe")));
        assert_eq!(outil_de_windows("ssh-keygen", &d), None);
        assert_eq!(outil_de_windows("C:\\x\\icacls.exe", &d), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn ecrire_remplace() {
        let f = std::env::temp_dir().join(format!("grenserveur-{}/a.txt", std::process::id()));
        ecrire(&f, "un", true).unwrap();
        ecrire(&f, "deux", true).unwrap();
        assert_eq!(lire(&f), "deux");
        let _ = std::fs::remove_dir_all(f.parent().unwrap());
    }
}
