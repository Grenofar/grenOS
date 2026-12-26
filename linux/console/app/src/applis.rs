//! Les applications de la Console : les navigateurs (celui qu'on choisit,
//! parmi ceux installés ou à installer), Spotify, Discord, YouTube…, et Steam
//! Big Picture. Une application s'ouvre PAR-DESSUS le jeu en cours, sans le
//! fermer : on écoute Spotify, on parle sur Discord, on revient au jeu.
//!
//! Pendant qu'une application a l'écran, la manette devient une souris
//! (manette.rs, avec le curseur de pointeur.rs) ; le bouton Xbox ramène à la
//! Console.

use crate::systeme::{dire, maison, sortie};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Vrai quand la Console a ouvert une application (ou un navigateur) et
/// qu'elle s'est cachée derrière : la manette sert alors de souris.
pub static MODE_SOURIS: AtomicBool = AtomicBool::new(false);

fn dans_le_path(programme: &str) -> Option<String> {
    std::env::var("PATH").unwrap_or_default().split(':')
        .map(|d| Path::new(d).join(programme))
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

/// La fenêtre du jeu, notée quand le bouton Xbox fait revenir la Console :
/// « Reprendre » la remet devant, même si Discord ou Spotify sont passés dessus.
static FENETRE_JEU: Mutex<Option<String>> = Mutex::new(None);

pub fn retenir_fenetre_du_jeu() {
    // Une application a l'écran : la fenêtre notée avant elle reste la bonne.
    if MODE_SOURIS.load(Ordering::SeqCst) { return; }
    let f = sortie("xdotool", &["getactivewindow"]).trim().to_string();
    *FENETRE_JEU.lock().unwrap() = (!f.is_empty()).then_some(f);
}

/// Un nouveau jeu se lance : l'ancienne fenêtre ne compte plus.
pub fn oublier_fenetre_du_jeu() { *FENETRE_JEU.lock().unwrap() = None; }

pub fn revenir_au_jeu() {
    if let (Some(f), Some(e)) = (crate::suivi::fenetre_du_jeu(), crate::fenetres::Ecran::ouvrir()) {
        e.activer(f);
        return;
    }
    if let Some(f) = FENETRE_JEU.lock().unwrap().clone() {
        let _ = Command::new("xdotool").args(["windowactivate", &f]).stderr(Stdio::null()).status();
    }
}

fn flatpaks() -> Vec<String> {
    sortie("flatpak", &["list", "--app", "--columns=application"]).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

fn detacher(programme: &str, arguments: &[String]) -> Result<(), String> {
    let mut c = Command::new(programme);
    c.args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    use std::os::unix::process::CommandExt;
    c.process_group(0);
    let mut enfant = c.spawn().map_err(|e| format!("{programme} : {e}"))?;
    // Ramassé quand il se ferme : la Console vit toute la session, et chaque
    // jeu ou application y laissait un processus zombie.
    std::thread::spawn(move || { let _ = enfant.wait(); });
    Ok(())
}

// ---------------------------------------------------------- navigateurs

/// Un navigateur connu : son nom, ses commandes (paquet Debian), son Flatpak,
/// et s'il est de la famille Chromium (mode application, plein écran).
struct Connu { cle: &'static str, nom: &'static str, commandes: &'static [&'static str], flatpak: Option<&'static str>, chromium: bool, a_installer: bool }

const CONNUS: &[Connu] = &[
    Connu { cle: "opera-gx", nom: "Opera GX", commandes: &["opera-gx"], flatpak: None, chromium: true, a_installer: false },
    Connu { cle: "opera", nom: "Opera", commandes: &["opera"], flatpak: Some("com.opera.Opera"), chromium: true, a_installer: false },
    Connu { cle: "chrome", nom: "Google Chrome", commandes: &["google-chrome", "google-chrome-stable"], flatpak: Some("com.google.Chrome"), chromium: true, a_installer: true },
    Connu { cle: "chromium", nom: "Chromium", commandes: &["chromium", "chromium-browser"], flatpak: Some("org.chromium.Chromium"), chromium: true, a_installer: false },
    Connu { cle: "brave", nom: "Brave", commandes: &["brave-browser", "brave"], flatpak: Some("com.brave.Browser"), chromium: true, a_installer: true },
    Connu { cle: "edge", nom: "Microsoft Edge", commandes: &["microsoft-edge", "microsoft-edge-stable"], flatpak: Some("com.microsoft.Edge"), chromium: true, a_installer: true },
    Connu { cle: "vivaldi", nom: "Vivaldi", commandes: &["vivaldi", "vivaldi-stable"], flatpak: Some("com.vivaldi.Vivaldi"), chromium: true, a_installer: true },
    Connu { cle: "firefox", nom: "Firefox", commandes: &["firefox-esr", "firefox"], flatpak: Some("org.mozilla.firefox"), chromium: false, a_installer: true },
    Connu { cle: "zen", nom: "Zen Browser", commandes: &["zen-browser"], flatpak: Some("app.zen_browser.zen"), chromium: false, a_installer: true },
    Connu { cle: "librewolf", nom: "LibreWolf", commandes: &["librewolf"], flatpak: Some("io.gitlab.librewolf-community"), chromium: false, a_installer: true },
];

#[derive(Serialize)]
pub struct Navigateur { cle: String, nom: String, installe: bool, flatpak: Option<String>, a_installer: bool }

#[derive(Serialize)]
pub struct Navigateurs { choisi: String, liste: Vec<Navigateur> }

fn chemin_choix() -> PathBuf {
    maison().join(".config/grenos-console/navigateur")
}

/// Comment lancer ce navigateur : (programme, arguments avant l'adresse).
fn lanceur(c: &Connu, installes: &[String]) -> Option<(String, Vec<String>)> {
    if let Some(p) = c.commandes.iter().find_map(|p| dans_le_path(p)) {
        return Some((p, vec![]));
    }
    let f = c.flatpak?;
    installes.iter().any(|i| i == f).then(|| ("flatpak".to_string(), vec!["run".into(), f.into()]))
}

#[tauri::command]
pub async fn console_navigateurs() -> Navigateurs {
    let installes = flatpaks();
    let liste: Vec<Navigateur> = std::iter::once(Navigateur { cle: "grenos".into(), nom: "Navigateur de la Console".into(), installe: true, flatpak: None, a_installer: false })
        .chain(CONNUS.iter().map(|c| Navigateur {
            cle: c.cle.into(), nom: c.nom.into(), installe: lanceur(c, &installes).is_some(),
            flatpak: c.flatpak.map(String::from), a_installer: c.a_installer,
        }))
        .filter(|n| n.installe || n.a_installer)
        .collect();
    let choisi = fs::read_to_string(chemin_choix()).ok().map(|t| t.trim().to_string())
        .filter(|c| liste.iter().any(|n| &n.cle == c && n.installe))
        .unwrap_or_else(|| "grenos".into());
    Navigateurs { choisi, liste }
}

#[tauri::command]
pub fn console_navigateur_choisir(cle: String) -> Result<(), String> {
    if cle != "grenos" && !CONNUS.iter().any(|c| c.cle == cle) {
        return Err("navigateur inconnu".into());
    }
    let f = chemin_choix();
    fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::write(f, cle).map_err(|e| e.to_string())
}

fn adresse_saine(url: &str) -> bool {
    url.starts_with("https://") && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Ouvrir une adresse dans le navigateur choisi. `appli` : sans barre
/// d'adresse (mode application des navigateurs Chromium). `tele` : l'interface
/// télé du site (YouTube), qui se pilote aux flèches — toujours dans la
/// fenêtre de la Console : un navigateur déjà ouvert ignorerait la demande.
pub fn ouvrir_web(app: &tauri::AppHandle, url: &str, appli: bool, tele: bool) -> Result<(), String> {
    if !adresse_saine(url) {
        return Err("Adresse refusée.".into());
    }
    let choisi = fs::read_to_string(chemin_choix()).map(|t| t.trim().to_string()).unwrap_or_default();
    let installes = flatpaks();
    if let Some(c) = CONNUS.iter().find(|c| c.cle == choisi && !tele) {
        if let Some((programme, mut args)) = lanceur(c, &installes) {
            if c.chromium {
                args.push("--start-fullscreen".into());
                args.push(if appli { format!("--app={url}") } else { url.to_string() });
            } else {
                args.push("--new-window".into());
                args.push(url.into());
            }
            crate::suivi::attendre_appli(app, c.cle.split('-').next().unwrap_or(c.cle), c.nom);
            detacher(&programme, &args)?;
            dire(&format!("web : {} dans {}", url.split('?').next().unwrap_or(""), c.nom));
            return Ok(());
        }
    }
    // Le navigateur de la Console (WebKit), toujours là.
    crate::navigateur::ouvrir(app, url, tele)
}

/// L'adresse est tapée ou choisie dans la Console ; « tele » est réservé à YouTube.
#[tauri::command]
pub fn console_ouvrir_web(app: tauri::AppHandle, url: String, appli: bool, tele: bool) -> Result<(), String> {
    ouvrir_web(&app, &url, appli, tele)
}

/// La Console se cache derrière l'application : la manette devient une souris.
pub fn passer_en_souris(app: &tauri::AppHandle) {
    crate::cacher(app);
    MODE_SOURIS.store(true, Ordering::SeqCst);
    crate::manette::tenir(true);
    crate::pointeur::montrer(app);
}

// --------------------------------------------------------- applications

/// Les applications de la Console. `flatpak` : une vraie application
/// (installée ou à installer depuis Flathub) ; `web` : un site en plein écran.
struct Appli { cle: &'static str, nom: &'static str, flatpak: Option<&'static str>, commande: Option<&'static str>, web: Option<&'static str>, tele: bool, classe: &'static str }

const APPLIS: &[Appli] = &[
    Appli { cle: "spotify", nom: "Spotify", flatpak: Some("com.spotify.Client"), commande: Some("spotify"), web: Some("https://open.spotify.com"), tele: false, classe: "spotify" },
    Appli { cle: "youtube", nom: "YouTube", flatpak: None, commande: None, web: Some("https://www.youtube.com/tv"), tele: true, classe: "youtube" },
    Appli { cle: "discord", nom: "Discord", flatpak: Some("com.discordapp.Discord"), commande: Some("discord"), web: Some("https://discord.com/app"), tele: false, classe: "discord" },
    Appli { cle: "twitch", nom: "Twitch", flatpak: None, commande: None, web: Some("https://www.twitch.tv"), tele: false, classe: "twitch" },
    Appli { cle: "netflix", nom: "Netflix", flatpak: None, commande: None, web: Some("https://www.netflix.com"), tele: false, classe: "netflix" },
    Appli { cle: "primevideo", nom: "Prime Video", flatpak: None, commande: None, web: Some("https://www.primevideo.com"), tele: false, classe: "primevideo" },
    Appli { cle: "deezer", nom: "Deezer", flatpak: Some("dev.aunetx.deezer"), commande: None, web: Some("https://www.deezer.com"), tele: false, classe: "deezer" },
];

/// Les classes de fenêtres des applications et navigateurs qu'on connaît.
pub fn classes_connues() -> impl Iterator<Item = &'static str> {
    APPLIS.iter().map(|a| a.classe).chain(CONNUS.iter().map(|c| c.cle.split('-').next().unwrap_or(c.cle)))
}

/// Le nom à montrer pour une fenêtre de cette classe.
pub fn nom_connu(classe: &str) -> Option<&'static str> {
    APPLIS.iter().find(|a| classe.contains(a.classe)).map(|a| a.nom)
        .or_else(|| CONNUS.iter().find(|c| classe.contains(c.cle.split('-').next().unwrap_or(c.cle))).map(|c| c.nom))
}

#[derive(Serialize)]
pub struct Application { cle: String, nom: String, installee: bool, ouverte: bool, flatpak: Option<String>, web: bool }

/// Une fenêtre de cette classe est-elle ouverte ? (xdotool, déjà dans grenOS.)
fn fenetre_de(classe: &str) -> Option<String> {
    sortie("xdotool", &["search", "--onlyvisible", "--class", classe]).lines().last().map(|l| l.trim().to_string()).filter(|l| !l.is_empty())
}

#[tauri::command]
pub async fn console_applications() -> Vec<Application> {
    let installes = flatpaks();
    APPLIS.iter().map(|a| {
        let native = a.flatpak.is_some_and(|f| installes.iter().any(|i| i == f)) || a.commande.and_then(dans_le_path).is_some();
        Application {
            cle: a.cle.into(), nom: a.nom.into(), installee: native || a.web.is_some(),
            ouverte: native && fenetre_de(a.classe).is_some(),
            flatpak: if native { None } else { a.flatpak.map(String::from) }, web: !native,
        }
    }).collect()
}

/// Ouvrir (ou ramener devant) une application — par-dessus le jeu, sans le fermer.
#[tauri::command]
pub fn console_application(app: tauri::AppHandle, cle: String) -> Result<(), String> {
    let a = APPLIS.iter().find(|a| a.cle == cle).ok_or("application inconnue")?;
    if let Some(f) = fenetre_de(a.classe) {
        let _ = Command::new("xdotool").args(["windowactivate", &f]).status();
        passer_en_souris(&app);
        return Ok(());
    }
    let installes = flatpaks();
    // Netflix, Prime Video : leurs films sont protégés (Widevine), et seuls
    // les vrais navigateurs savent les lire.
    let protege = matches!(a.cle, "netflix" | "primevideo" | "spotify" | "deezer");
    if let Some(f) = a.flatpak.filter(|f| installes.iter().any(|i| i == f)) {
        crate::suivi::attendre_appli(&app, a.classe, a.nom);
        detacher("flatpak", &["run".into(), f.into()])?;
    } else if let Some(c) = a.commande.and_then(dans_le_path) {
        crate::suivi::attendre_appli(&app, a.classe, a.nom);
        detacher(&c, &[])?;
    } else if let Some(w) = a.web {
        let choisi = fs::read_to_string(chemin_choix()).map(|t| t.trim().to_string()).unwrap_or_default();
        if protege && !CONNUS.iter().any(|c| c.cle == choisi && lanceur(c, &installes).is_some()) {
            return Err(format!("{} a besoin d'un vrai navigateur : choisis-en un dans Navigateur (Chrome, Brave, Opera, Firefox…).", a.nom));
        }
        return ouvrir_web(&app, w, true, a.tele);
    } else {
        return Err(format!("{} n'est pas installé.", a.nom));
    }
    dire(&format!("application : {}", a.nom));
    Ok(())
}

/// Une fenêtre de réglage du bureau (parametres.rs), avec le petit rond.
pub fn ouvrir_fenetre(app: &tauri::AppHandle, programme: &str, argument: &str, classe: &str, nom: &str) -> Result<(), String> {
    let chemin = dans_le_path(programme).ok_or_else(|| format!("{nom} : {programme} n'est pas installé."))?;
    crate::suivi::attendre_appli(app, classe, nom);
    let arguments: Vec<String> = if argument.is_empty() { vec![] } else { vec![argument.into()] };
    detacher(&chemin, &arguments)
}

// ---------------------------------------------------- Steam Big Picture

/// Les liens de Steam utiles à la manette : Big Picture, les amis, les
/// téléchargements, la page d'un jeu dans la bibliothèque ou la boutique.
fn lien_steam(lien: &str) -> Option<String> {
    let numero = |s: &str| s.parse::<u32>().ok();
    Some(match lien.split_once(':') {
        None => match lien {
            "bigpicture" => "steam://open/bigpicture".into(),
            "amis" => "steam://open/friends".into(),
            "telechargements" => "steam://open/downloads".into(),
            _ => return None,
        },
        Some(("jeu", id)) => format!("steam://nav/games/details/{}", numero(id)?),
        Some(("boutique", id)) => format!("steam://store/{}", numero(id)?),
        _ => return None,
    })
}

#[tauri::command]
pub fn console_steam(app: tauri::AppHandle, lien: String) -> Result<(), String> {
    let url = lien_steam(&lien).ok_or("lien Steam refusé")?;
    if !steam_installe() { return Err("Steam n'est pas installé.".into()); }
    // Big Picture lit la manette lui-même : pas de souris par-dessus (suivi.rs).
    crate::suivi::attendre_appli(&app, "steam", "Steam");
    ouvrir_steam(&[&url])
}

fn steam_en_flatpak() -> bool { flatpaks().iter().any(|f| f == "com.valvesoftware.Steam") }

pub fn steam_installe() -> bool { steam_en_flatpak() || dans_le_path("steam").is_some() }

/// Lancer Steam, ou lui passer un lien s'il tourne déjà.
pub fn ouvrir_steam(arguments: &[&str]) -> Result<(), String> {
    let arguments = arguments.iter().map(|a| a.to_string());
    if steam_en_flatpak() {
        detacher("flatpak", &["run".to_string(), "com.valvesoftware.Steam".into()].into_iter().chain(arguments).collect::<Vec<_>>())
    } else if let Some(s) = dans_le_path("steam") {
        detacher(&s, &arguments.collect::<Vec<_>>())
    } else {
        Err("Steam n'est pas installé.".into())
    }
}

// ------------------------------------------------------------- Discord
//
// Sans compte ni jeton : Discord tourne-t-il, et prend-il le micro ? Un
// programme de discussion qui écoute le micro, c'est qu'on est en vocal.

#[derive(Serialize, PartialEq, Debug)]
pub struct DiscordIci { ouvert: bool, vocal: bool, muet: bool }

/// (numéros des prises de micro de Discord, toutes coupées ?)
fn micros_discord(json: &str) -> (Vec<u64>, bool) {
    let v: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
    let mut numeros = vec![];
    let mut muet = true;
    for s in v.as_array().into_iter().flatten() {
        let p = &s["properties"];
        let discord = ["application.process.binary", "application.name", "node.name", "pipewire.access.portal.app_id"].iter()
            .any(|c| p[*c].as_str().is_some_and(|t| { let t = t.to_lowercase(); t.contains("discord") || t.contains("vesktop") || t.contains("webcord") }));
        if let (true, Some(n)) = (discord, s["index"].as_u64()) {
            numeros.push(n);
            muet &= s["mute"].as_bool().unwrap_or(false);
        }
    }
    let muet = muet && !numeros.is_empty();
    (numeros, muet)
}

fn prises_micro() -> (Vec<u64>, bool) {
    micros_discord(&sortie("pactl", &["-f", "json", "list", "source-outputs"]))
}

#[tauri::command]
pub async fn console_discord_ici() -> DiscordIci {
    let (micros, muet) = prises_micro();
    let ouvert = !micros.is_empty() || !sortie("pgrep", &["-ix", "discord|vesktop|webcord"]).trim().is_empty();
    DiscordIci { ouvert, vocal: !micros.is_empty(), muet }
}

/// Couper ou rendre le micro à Discord, sans quitter le jeu.
#[tauri::command]
pub async fn console_discord_micro() -> Result<DiscordIci, String> {
    let (micros, muet) = prises_micro();
    if micros.is_empty() { return Err("Discord n'utilise pas le micro en ce moment.".into()); }
    for n in micros {
        let ok = Command::new("pactl").args(["set-source-output-mute", &n.to_string(), if muet { "0" } else { "1" }]).status().map(|s| s.success()).unwrap_or(false);
        if !ok { return Err("Le micro n'a pas répondu.".into()); }
    }
    Ok(DiscordIci { ouvert: true, vocal: true, muet: !muet })
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn steam() {
        assert_eq!(lien_steam("bigpicture").unwrap(), "steam://open/bigpicture");
        assert_eq!(lien_steam("jeu:730").unwrap(), "steam://nav/games/details/730");
        assert!(lien_steam("jeu:7;rm").is_none());
        assert!(lien_steam("autre").is_none());
    }

    #[test]
    fn discord_en_vocal() {
        let j = r#"[{"index":7,"mute":false,"properties":{"application.name":"WEBRTC VoiceEngine","application.process.binary":"Discord"}},
                    {"index":9,"mute":true,"properties":{"application.process.binary":"obs"}}]"#;
        assert_eq!(micros_discord(j), (vec![7], false));
        assert_eq!(micros_discord("[]"), (vec![], false));
        assert_eq!(micros_discord("pas du json"), (vec![], false));
    }

    #[test]
    fn adresses() {
        assert!(adresse_saine("https://www.youtube.com/tv"));
        assert!(!adresse_saine("http://exemple"));
        assert!(!adresse_saine("file:///etc"));
    }
}
