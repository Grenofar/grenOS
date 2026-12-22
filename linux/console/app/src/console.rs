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

/// Revenir sur grenOS. En session Console, le bureau n'est pas là : on l'ouvre
/// (suivi.rs). Sinon il est dessous. La Console, elle, reste ouverte.
/// Le bouton Xbox (manette.rs) ou « grenOS Console » dans le menu la rappellent.
#[tauri::command]
pub async fn console_bureau(app: tauri::AppHandle) -> Geste {
    crate::suivi::ouvrir_bureau(&app);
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

/// L'écran de connexion à la manette, ou celui de grenOS (droits système).
fn connexion_manette(oui: bool) {
    const AIDE: &str = "/usr/lib/grenos-console/connexion-choix";
    if !Path::new(AIDE).is_file() { return; }
    let ok = Command::new("pkexec").args([AIDE, if oui { "activer" } else { "desactiver" }]).stdin(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
    dire(&format!("connexion à la manette : {} ({})", if oui { "oui" } else { "non" }, if ok { "fait" } else { "refusé" }));
}

static PRETE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// La page est dessinée : le chargement du démarrage peut s'effacer.
#[tauri::command]
pub fn console_prete() {
    PRETE.store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = Command::new("pkill").args(["-TERM", "-u", &sortie("id", &["-u"]).trim().to_string(), "-f", "^/usr/bin/grenos-console --chargement"]).status();
}

/// En session Console, rien n'est dessous : une page qui ne se dessine pas
/// serait un écran vide. On s'arrête alors en échec, et la session (paquet,
/// systeme/session) relance la Console, puis ouvre le bureau.
pub fn garde_de_la_page() {
    if !crate::suivi::en_session() { return; }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(40));
        if !PRETE.load(std::sync::atomic::Ordering::SeqCst) {
            dire("la page ne s'est pas dessinée en 40 s : on s'arrête");
            std::process::exit(3);
        }
    });
}

#[derive(Serialize)]
pub struct Demarrage { choix: String }

/// Au démarrage, grenOS ou la Console. Le fichier ~/.config/grenos/demarrage
/// n'existe que si la personne choisit la Console ; grenos-session le lit
/// (et ne fait rien si la Console n'est pas installée).
#[tauri::command]
pub async fn console_demarrage(choix: Option<String>) -> Result<Demarrage, String> {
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
    // L'écran de connexion à la manette va avec ce choix.
    if let Some(c) = &choix { connexion_manette(c == "console"); }
    Ok(Demarrage { choix: if console { "console" } else { "grenos" }.into() })
}

// ------------------------------------------------------ le jeu ouvert

#[derive(Serialize, Clone, PartialEq)]
pub struct JeuOuvert { origine: String, id: String }

#[derive(Serialize)]
pub struct Ouvert { jeu: Option<JeuOuvert> }

/// Les jeux installés par le lanceur Epic et par Heroic, avec leur dossier :
/// c'est à lui qu'on reconnaît leurs processus.
fn dossiers_des_jeux() -> Vec<(JeuOuvert, String)> {
    let m = maison();
    let mut jeux = vec![];
    let journal = fs::read_to_string(m.join(".local/share/com.epicgames.eglv2/installations.jsonl")).unwrap_or_default();
    jeux.extend(dossiers_epic(&journal));
    for r in [".var/app/com.heroicgameslauncher.hgl/config/heroic", ".config/heroic"] {
        let lire = |f: &str| fs::read_to_string(m.join(r).join(f)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).unwrap_or_default();
        for (id, j) in lire("legendaryConfig/legendary/installed.json").as_object().into_iter().flatten() {
            if let Some(d) = j["install_path"].as_str() { jeux.push((JeuOuvert { origine: "heroic-legendary".into(), id: id.clone() }, d.into())); }
        }
        for j in lire("gog_store/installed.json")["installed"].as_array().into_iter().flatten() {
            if let (Some(id), Some(d)) = (j["appName"].as_str(), j["install_path"].as_str()) { jeux.push((JeuOuvert { origine: "heroic-gog".into(), id: id.into() }, d.into())); }
        }
    }
    // Un dossier trop court (« / », le dossier personnel) prendrait tout.
    jeux.retain(|(_, d)| d.starts_with('/') && d.trim_end_matches('/').matches('/').count() >= 2 && Path::new(d.trim_end_matches('/')) != m);
    jeux
}

/// Le journal du lanceur Epic : la dernière ligne d'une installation l'emporte.
fn dossiers_epic(journal: &str) -> Vec<(JeuOuvert, String)> {
    let mut vus: Vec<(JeuOuvert, String)> = vec![];
    for v in journal.lines().filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()) {
        let t = |c: &str| v[c].as_str().unwrap_or("");
        if t("artifactId").is_empty() { continue; }
        let j = JeuOuvert { origine: "epic".into(), id: format!("{}:{}:{}", t("namespace"), t("itemId"), t("artifactId")) };
        vus.retain(|(x, _)| *x != j);
        if v["removed"].as_bool() != Some(true) && !t("dir").is_empty() { vus.push((j, t("dir").into())); }
    }
    vus
}

/// Ce processus est-il ce jeu ? Un programme Windows (.exe), nommé ou lancé
/// depuis le dossier du jeu. Wine écrit « Z:\\mnt\\jeux » pour « /mnt/jeux ».
fn est_du_jeu(ligne: &str, courant: &str, dossier: &str) -> bool {
    let l = ligne.replace('\\', "/").to_lowercase();
    if !l.contains(".exe") { return false; }
    let d = format!("{}/", dossier.trim_end_matches('/').to_lowercase());
    l.contains(&d) || format!("{}/", courant.to_lowercase()).starts_with(&d)
}

/// Les jeux qui tournent, et leurs processus. Steam : le « reaper » de chaque
/// jeu porte « SteamLaunch AppId=… ». Epic et Heroic : leur dossier. Flatpak :
/// `flatpak ps` (sans processus : `flatpak kill` les connaît).
fn jeux_qui_tournent() -> Vec<(JeuOuvert, Vec<u32>)> {
    let mut vus: Vec<(JeuOuvert, Vec<u32>)> = vec![];
    let dossiers = dossiers_des_jeux();
    let moi = std::process::id();
    if let Ok(entrees) = fs::read_dir("/proc") {
        for e in entrees.flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
            let Ok(brut) = fs::read(e.path().join("cmdline")) else { continue };
            let ligne = String::from_utf8_lossy(&brut).replace('\0', " ");
            if pid != moi && !ligne.contains("SteamLaunch") {
                let courant = fs::read_link(e.path().join("cwd")).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
                if let Some((j, _)) = dossiers.iter().find(|(_, d)| est_du_jeu(&ligne, &courant, d)) {
                    match vus.iter_mut().find(|(v, _)| v == j) { Some((_, p)) => p.push(pid), None => vus.push((j.clone(), vec![pid])) }
                }
                continue;
            }
            if let Some(id) = ligne.split_whitespace().find_map(|m| m.strip_prefix("AppId=")) {
                let j = JeuOuvert { origine: "steam".into(), id: id.into() };
                if !vus.iter().any(|(v, _)| v == &j) { vus.push((j, vec![pid])); }
            }
        }
    }
    // Flatpak : seulement les jeux du catalogue de GrenLaunch (Discord, le
    // navigateur… sont des Flatpak aussi, et ne sont pas des jeux).
    let jeux_flatpak = jeux_flatpak();
    for app in sortie("flatpak", &["ps", "--columns=application"]).lines().map(str::trim) {
        if !jeux_flatpak.iter().any(|j| j == app) { continue; }
        let j = JeuOuvert { origine: "flatpak".into(), id: app.into() };
        if !vus.iter().any(|(v, _)| v == &j) { vus.push((j, vec![])); }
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
pub fn console_suivre(app: tauri::AppHandle, origine: String, id: String) {
    crate::applis::oublier_fenetre_du_jeu();
    crate::suivi::attendre_jeu(&app, &origine, &id);
    *SUIVI.lock().unwrap() = Some(Suivi { jeu: JeuOuvert { origine, id }, vu: false });
}

/// Le lancement a échoué : on n'attend plus rien.
#[tauri::command]
pub fn console_oublier() {
    *SUIVI.lock().unwrap() = None;
    crate::suivi::oublier();
}

/// Un jeu quitté depuis son propre menu : la Console revient d'elle-même et
/// oublie le jeu ouvert. Seulement après l'avoir vu tourner une fois (Steam
/// met parfois longtemps à démarrer un jeu).
pub fn surveiller_jeu(app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(3));
        let mut garde = SUIVI.lock().unwrap();
        let Some(suivi) = garde.as_mut() else { continue };
        // En nuage, rien ne tourne ici.
        if suivi.jeu.origine == "nuage" { continue; }
        let tourne = jeux_qui_tournent().iter().any(|(j, _)| j == &suivi.jeu);
        if tourne { suivi.vu = true; continue; }
        if suivi.vu {
            *garde = None;
            drop(garde);
            crate::suivi::oublier();
            let _ = app.emit("console-jeu-ferme", ());
            // Parti sur le bureau, on y reste ; sinon la Console revient.
            if !crate::suivi::BUREAU.load(std::sync::atomic::Ordering::SeqCst) { crate::montrer_bientot(&app); }
        }
    });
}

/// Fermer le jeu ouvert. Steam : on arrête le groupe de processus de son
/// reaper (le jeu et ses enfants, Proton compris). Epic et Heroic : les
/// processus du jeu, un par un — leur groupe est celui du lanceur, qui doit
/// rester. Flatpak : `flatpak kill`.
#[tauri::command]
pub async fn console_fermer_jeu(origine: String, id: String) -> Result<Geste, String> {
    console_oublier();
    match origine.as_str() {
        "steam" => {
            let pid = jeux_qui_tournent().into_iter().find(|(j, _)| j.origine == "steam" && j.id == id).and_then(|(_, p)| p.first().copied());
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
        "epic" | "heroic-legendary" | "heroic-gog" => {
            let cible = JeuOuvert { origine, id };
            let processus = move || jeux_qui_tournent().into_iter().find(|(j, _)| *j == cible).map(|(_, p)| p).unwrap_or_default();
            let arreter = |signal: &str, p: &[u32]| { let _ = Command::new("kill").arg(signal).args(p.iter().map(|x| x.to_string())).stderr(Stdio::null()).status(); };
            let p = processus();
            if p.is_empty() { return Ok(Geste { geste: "déjà fermé".into() }); }
            arreter("-TERM", &p);
            // Six secondes pour partir proprement ; ce qui reste est arrêté net.
            for _ in 0..12 {
                std::thread::sleep(Duration::from_millis(500));
                if processus().is_empty() { return Ok(Geste { geste: "fermé".into() }); }
            }
            arreter("-KILL", &processus());
            std::thread::sleep(Duration::from_millis(700));
            if processus().is_empty() { Ok(Geste { geste: "arrêté".into() }) } else { Err("Le jeu ne s'est pas fermé : quitte-le depuis son menu.".into()) }
        }
        _ => Err("La Console ne sait pas fermer ce jeu : quitte-le depuis son menu.".into()),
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
    fn jeux_epic_par_leur_dossier() {
        let journal = concat!(
            "{\"version\":1}\n",
            "{\"namespace\":\"fn\",\"itemId\":\"4f\",\"artifactId\":\"Fortnite\",\"dir\":\"/ancien/lieu/Fortnite\"}\n",
            "{\"namespace\":\"rl\",\"itemId\":\"53\",\"artifactId\":\"Sugar\",\"dir\":\"/home/lea/Games/rl\",\"removed\":true}\n",
            "{\"namespace\":\"fn\",\"itemId\":\"4f\",\"artifactId\":\"Fortnite\",\"dir\":\"/mnt/jeux/Fortnite\"}\n");
        let d = dossiers_epic(journal);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].0.id.as_str(), d[0].1.as_str()), ("fn:4f:Fortnite", "/mnt/jeux/Fortnite"));
        assert!(est_du_jeu("Z:\\mnt\\jeux\\Fortnite\\FortniteGame\\FortniteClient.exe -x", "/", "/mnt/jeux/Fortnite"));
        assert!(est_du_jeu("FortniteClient.exe", "/mnt/jeux/Fortnite/Binaries", "/mnt/jeux/Fortnite/"));
        // Ni un éditeur ouvert sur le dossier, ni un voisin au nom proche, ni le lanceur.
        assert!(!est_du_jeu("nano /mnt/jeux/Fortnite/notes.txt", "/mnt/jeux/Fortnite", "/mnt/jeux/Fortnite"));
        assert!(!est_du_jeu("Z:/mnt/jeux/Fortnite2/jeu.exe", "/", "/mnt/jeux/Fortnite"));
        assert!(!est_du_jeu("EpicGamesLauncher", "/home/lea", "/mnt/jeux/Fortnite"));
    }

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
