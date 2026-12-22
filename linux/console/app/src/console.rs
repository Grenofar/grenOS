//! Les commandes propres à la Console : version et mises à jour (GitHub,
//! paquet à part), désinstaller, réveil par la manette, veille, bureau,
//! démarrage, et le jeu ouvert en arrière-plan.

use crate::systeme::{dire, maison, privilegie, sortie};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;
use tauri::Emitter;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const DEPOT: &str = "Grenofar/grenOS";
const REVEIL: &str = "/usr/lib/grenos-console/grenos-console-reveil";

// ------------------------------------------------------------ version

#[derive(Serialize)]
pub struct Etat {
    installe: bool,
    version: String,
    disponible: Option<String>,
    reveil: Option<bool>,
}

/// La dernière version publiée de la Console : la plus récente « console-v… »
/// des versions GitHub du dépôt. Demandée seulement quand on clique.
fn derniere_version() -> Result<String, String> {
    let texte = sortie("curl", &["-fsSL", "--max-time", "15", "-H", "Accept: application/vnd.github+json",
        &format!("https://api.github.com/repos/{DEPOT}/releases?per_page=40")]);
    let v: serde_json::Value = serde_json::from_str(&texte).map_err(|_| "GitHub ne répond pas. Vérifie la connexion.".to_string())?;
    v.as_array().into_iter().flatten()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter_map(|r| r["tag_name"].as_str()?.strip_prefix("console-v").map(String::from))
        .find(|v| version_saine(v))
        .ok_or_else(|| "Aucune version de grenOS Console n'est encore publiée.".into())
}

fn version_saine(v: &str) -> bool {
    let p: Vec<&str> = v.split('.').collect();
    p.len() == 3 && p.iter().all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit()))
}

fn plus_recente(a: &str, b: &str) -> bool {
    let n = |v: &str| v.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    n(a) > n(b)
}

#[tauri::command]
pub async fn console_etat(en_ligne: bool) -> Etat {
    let reveil = Path::new(REVEIL).is_file().then(|| sortie(REVEIL, &["etat"]).trim() == "active");
    let disponible = if en_ligne { derniere_version().ok().filter(|d| plus_recente(d, VERSION)) } else { None };
    Etat { installe: Path::new("/usr/bin/grenos-console").is_file(), version: VERSION.into(), disponible, reveil }
}

#[derive(Serialize, Clone)]
struct Avance { cle: String, part: Option<u32>, texte: Option<String>, fin: bool, bien: bool }

fn avancer(app: &tauri::AppHandle, cle: &str, part: Option<u32>, texte: &str) {
    let _ = app.emit("installation", Avance { cle: cle.into(), part, texte: Some(texte.into()), fin: false, bien: false });
}

/// Mettre à jour la Console : le paquet de la dernière version publiée, et
/// lui seul. Téléchargé depuis GitHub, somme vérifiée, installé, effacé.
#[tauri::command]
pub fn console_installer(app: tauri::AppHandle, cle: String) -> Result<(), String> {
    std::thread::spawn(move || {
        let bien = (|| -> Result<(), String> {
            avancer(&app, &cle, Some(3), "Je demande la dernière version à GitHub…");
            let v = derniere_version()?;
            let dossier = maison().join(".cache/grenos/console");
            fs::create_dir_all(&dossier).map_err(|e| e.to_string())?;
            let nom = format!("grenos-console_{v}_amd64.deb");
            let base = format!("https://github.com/{DEPOT}/releases/download/console-v{v}");
            let deb = dossier.join(&nom);
            let sommes = dossier.join("SHA256SUMS");
            avancer(&app, &cle, Some(15), &format!("Téléchargement de la version {v} depuis GitHub…"));
            for (url, chemin) in [(format!("{base}/{nom}"), &deb), (format!("{base}/SHA256SUMS"), &sommes)] {
                // --proto =https : jamais d'autre chose que https, redirections comprises.
                let ok = Command::new("curl").args(["-fsSL", "--proto", "=https", "--max-time", "300", "-o"]).arg(chemin).arg(&url)
                    .status().map(|s| s.success()).unwrap_or(false);
                if !ok { return Err("Le téléchargement a échoué. Vérifie la connexion.".into()); }
            }
            avancer(&app, &cle, Some(70), "Vérification…");
            let attendu = fs::read_to_string(&sommes).unwrap_or_default().lines()
                .find(|l| l.ends_with(&nom)).and_then(|l| l.split_whitespace().next()).map(String::from)
                .ok_or("La somme de contrôle manque.")?;
            let calcule = sortie("sha256sum", &[&deb.to_string_lossy()]).split_whitespace().next().unwrap_or("").to_string();
            if calcule != attendu { return Err("Le fichier téléchargé ne correspond pas : rien n'est installé.".into()); }
            avancer(&app, &cle, Some(80), "Installation…");
            let p = privilegie();
            let ok = Command::new(&p[0]).args(&p[1..]).args(["apt-get", "install", "-y"]).arg(&deb)
                .stdin(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
            let _ = fs::remove_file(&deb);
            let _ = fs::remove_file(&sommes);
            if !ok { return Err("L'installation a échoué.".into()); }
            Ok(())
        })();
        if let Err(e) = &bien { dire(&format!("mise à jour : {e}")); avancer(&app, &cle, None, e); }
        let _ = app.emit("installation", Avance { cle: cle.clone(), part: Some(100), texte: None, fin: true, bien: bien.is_ok() });
    });
    Ok(())
}

/// Tout ce que la Console a pu poser dans le dossier de la personne.
fn traces_personnelles() -> Vec<PathBuf> {
    let m = maison();
    vec![
        m.join(".local/share/fr.grenos.console"),
        m.join(".cache/fr.grenos.console"),
        m.join(".cache/grenos/console"),
        m.join(".config/grenos-console"),
        m.join(".config/grenos/demarrage"),
    ]
}

/// Désinstaller : le paquet (prerm et postrm rendent les ports USB et
/// effacent ce que la Console a créé), puis les traces dans le dossier
/// personnel. Le PC est comme avant ; la Console se ferme.
#[tauri::command]
pub fn console_desinstaller(app: tauri::AppHandle) -> Result<(), String> {
    let p = privilegie();
    let ok = Command::new(&p[0]).args(&p[1..]).args(["apt-get", "purge", "-y", "grenos-console"])
        .stdin(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
    if !ok {
        return Err("La désinstallation a été refusée ou a échoué : rien n'a changé.".into());
    }
    for t in traces_personnelles() {
        let _ = if t.is_dir() { fs::remove_dir_all(&t) } else { fs::remove_file(&t) };
    }
    dire("désinstallée");
    std::thread::spawn(move || { std::thread::sleep(Duration::from_secs(2)); app.exit(0); });
    Ok(())
}

// --------------------------------------------------- manette, veille

#[derive(Serialize)]
pub struct Geste { geste: String }

#[tauri::command]
pub fn console_reveil_manette(actif: bool) -> Result<Geste, String> {
    let ordre = if actif { "activer" } else { "desactiver" };
    let ok = Command::new("pkexec").args([REVEIL, ordre]).stdin(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
    if ok { Ok(Geste { geste: ordre.into() }) } else { Err("Réglage refusé : rien n'a changé.".into()) }
}

#[tauri::command]
pub fn console_veille() -> Result<Geste, String> {
    Command::new("systemctl").arg("suspend").spawn().map_err(|e| e.to_string())?;
    Ok(Geste { geste: "systemctl suspend".into() })
}

#[tauri::command]
pub fn console_quitter(app: tauri::AppHandle) {
    app.exit(0);
}

/// Le bureau grenOS est sous la Console : on la cache, elle reste ouverte.
/// Le bouton Xbox (manette.rs) ou « grenOS Console » dans le menu la rappellent.
#[tauri::command]
pub fn console_bureau(app: tauri::AppHandle) -> Geste {
    crate::cacher(&app);
    Geste { geste: "bureau".into() }
}

#[tauri::command]
pub fn console_cacher(app: tauri::AppHandle) {
    crate::cacher(&app);
    crate::applis::revenir_au_jeu();
}

/// Éteindre le PC (la page a demandé confirmation).
#[tauri::command]
pub fn console_eteindre() -> Result<Geste, String> {
    Command::new("systemctl").arg("poweroff").spawn().map_err(|e| e.to_string())?;
    Ok(Geste { geste: "systemctl poweroff".into() })
}

#[derive(Serialize)]
pub struct Demarrage { choix: String }

/// Au démarrage, grenOS ou la Console. Le fichier ~/.config/grenos/demarrage
/// n'existe que si la personne choisit la Console ; grenos-session le lit
/// (et ne fait rien si la Console n'est pas installée).
#[tauri::command]
pub fn console_demarrage(choix: Option<String>) -> Result<Demarrage, String> {
    let chemin = maison().join(".config/grenos/demarrage");
    match choix.as_deref() {
        Some("console") => {
            fs::create_dir_all(chemin.parent().unwrap()).map_err(|e| e.to_string())?;
            fs::write(&chemin, "console\n").map_err(|e| e.to_string())?;
        }
        Some("grenos") => { let _ = fs::remove_file(&chemin); }
        Some(_) => return Err("choix inconnu".into()),
        None => {}
    }
    let console = fs::read_to_string(&chemin).map(|t| t.trim() == "console").unwrap_or(false);
    Ok(Demarrage { choix: if console { "console" } else { "grenos" }.into() })
}

// ------------------------------------------------------ le jeu ouvert

#[derive(Serialize, Clone, PartialEq)]
pub struct JeuOuvert { origine: String, id: String }

#[derive(Serialize)]
pub struct Ouvert { jeu: Option<JeuOuvert> }

/// Les jeux qui tournent : Steam (le « reaper » de chaque jeu porte
/// « SteamLaunch AppId=… »), et les applications Flatpak qui ne sont ni
/// Steam ni Heroic. (pid du reaper pour Steam.)
fn jeux_qui_tournent() -> Vec<(JeuOuvert, Option<u32>)> {
    let mut vus = vec![];
    if let Ok(entrees) = fs::read_dir("/proc") {
        for e in entrees.flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
            let Ok(brut) = fs::read(e.path().join("cmdline")) else { continue };
            let ligne = String::from_utf8_lossy(&brut).replace('\0', " ");
            if !ligne.contains("SteamLaunch") { continue; }
            if let Some(id) = ligne.split_whitespace().find_map(|m| m.strip_prefix("AppId=")) {
                let j = JeuOuvert { origine: "steam".into(), id: id.into() };
                if !vus.iter().any(|(v, _)| v == &j) { vus.push((j, Some(pid))); }
            }
        }
    }
    // Flatpak : seulement les jeux du catalogue de GrenLaunch (Discord, le
    // navigateur… sont des Flatpak aussi, et ne sont pas des jeux).
    let jeux_flatpak = jeux_flatpak();
    for app in sortie("flatpak", &["ps", "--columns=application"]).lines().map(str::trim) {
        if !jeux_flatpak.iter().any(|j| j == app) { continue; }
        let j = JeuOuvert { origine: "flatpak".into(), id: app.into() };
        if !vus.iter().any(|(v, _)| v == &j) { vus.push((j, None)); }
    }
    vus
}

static CATALOGUE: &str = include_str!("../../../config/includes.chroot/usr/share/grenos/jeux.json");

/// Les identifiants Flatpak des jeux du catalogue (pas ceux des plateformes).
fn jeux_flatpak() -> Vec<String> {
    let v: serde_json::Value = serde_json::from_str(CATALOGUE).unwrap_or_default();
    v["jeux"].as_array().into_iter().flatten()
        .filter(|j| j["source"] == "flatpak")
        .filter_map(|j| j["identifiant"].as_str().map(String::from))
        .collect()
}

#[tauri::command]
pub async fn console_jeu_ouvert() -> Ouvert {
    Ouvert { jeu: jeux_qui_tournent().into_iter().map(|(j, _)| j).next() }
}

struct Suivi { jeu: JeuOuvert, vu: bool }
static SUIVI: Mutex<Option<Suivi>> = Mutex::new(None);

/// La page dit quel jeu elle vient de lancer ; on le regarde vivre.
#[tauri::command]
pub fn console_suivre(origine: String, id: String) {
    crate::applis::oublier_fenetre_du_jeu();
    *SUIVI.lock().unwrap() = Some(Suivi { jeu: JeuOuvert { origine, id }, vu: false });
}

/// Un jeu quitté depuis son propre menu : la Console revient d'elle-même et
/// oublie le jeu ouvert. Seulement après l'avoir vu tourner une fois (Steam
/// met parfois longtemps à démarrer un jeu).
pub fn surveiller_jeu(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(3));
        let mut garde = SUIVI.lock().unwrap();
        let Some(suivi) = garde.as_mut() else { continue };
        if suivi.jeu.origine != "steam" && suivi.jeu.origine != "flatpak" { continue; }
        let tourne = jeux_qui_tournent().iter().any(|(j, _)| j == &suivi.jeu);
        if tourne { suivi.vu = true; continue; }
        if suivi.vu {
            *garde = None;
            drop(garde);
            let _ = app.emit("console-jeu-ferme", ());
            crate::montrer(&app);
        }
    });
}

/// Fermer le jeu ouvert. Steam : on arrête le groupe de processus de son
/// reaper (le jeu et ses enfants, Proton compris). Flatpak : `flatpak kill`.
#[tauri::command]
pub fn console_fermer_jeu(origine: String, id: String) -> Result<Geste, String> {
    *SUIVI.lock().unwrap() = None;
    match origine.as_str() {
        "steam" => {
            let pid = jeux_qui_tournent().into_iter().find(|(j, _)| j.origine == "steam" && j.id == id).and_then(|(_, p)| p);
            let Some(pid) = pid else { return Ok(Geste { geste: "déjà fermé".into() }) };
            let groupe = fs::read_to_string(format!("/proc/{pid}/stat")).ok()
                .and_then(|s| s.rsplit(')').next().and_then(|r| r.split_whitespace().nth(2)).and_then(|g| g.parse::<u32>().ok()));
            let cible = match groupe { Some(g) if g > 1 => format!("-{g}"), _ => pid.to_string() };
            Command::new("kill").args(["-TERM", "--", &cible]).status().map_err(|e| e.to_string())?;
            Ok(Geste { geste: format!("kill -TERM {cible}") })
        }
        "flatpak" => {
            if !id.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c)) { return Err("identifiant refusé".into()); }
            Command::new("flatpak").args(["kill", &id]).status().map_err(|e| e.to_string())?;
            Ok(Geste { geste: format!("flatpak kill {id}") })
        }
        _ => Err("grenOS ne sait pas encore fermer ce jeu : quitte-le depuis son menu.".into()),
    }
}

/// Une ligne de la page dans le journal de l'application.
#[tauri::command]
pub fn console_journal(texte: String) {
    dire(&format!("page : {}", texte.chars().take(200).collect::<String>()));
}

/// Le lanceur Epic (paquet Debian) : la Console renvoie à GrenPlace, qui a la
/// fenêtre d'installation de grenOS.
#[tauri::command]
pub fn installer() -> Result<(), String> {
    Err("Installe le lanceur Epic depuis GrenPlace, sur le bureau grenOS.".into())
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn flatpak_seulement_les_jeux() {
        let j = jeux_flatpak();
        assert!(j.iter().any(|x| x == "net.supertuxkart.SuperTuxKart"));
        assert!(!j.iter().any(|x| x == "com.valvesoftware.Steam" || x == "com.discordapp.Discord"));
    }

    #[test]
    fn versions() {
        assert!(version_saine("0.2.0"));
        assert!(!version_saine("0.2"));
        assert!(!version_saine("0.2.x"));
        assert!(plus_recente("0.10.0", "0.9.9"));
        assert!(!plus_recente("0.2.0", "0.2.0"));
    }
}
