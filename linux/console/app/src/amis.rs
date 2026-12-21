//! Les amis Steam et Epic, et ce à quoi ils jouent.
//!
//! Steam : le compte connecté sur ce PC (loginusers.vdf, « MostRecent »), sa
//! liste d'amis et leur présence par l'API Web de Steam — qui demande une clé
//! personnelle (steamcommunity.com/dev/apikey), donnée une fois dans
//! Réglages → Amis et gardée dans ~/.config/grenos-console/steam-cle (0600).
//! Rien n'est envoyé ailleurs qu'à Steam, et seulement quand la Console est
//! à l'écran. Un ami au profil privé n'apparaît pas : c'est son choix.
//!
//! Epic : on voit si un compte est connecté (Heroic ou le lanceur d'Epic) ;
//! la présence des amis Epic passe par un protocole à part (XMPP), à venir.

use crate::systeme::maison;
use serde::Serialize;
use std::fs;
use std::path::PathBuf;

#[derive(Serialize)]
pub struct Compte { plateforme: String, connecte: bool, message: Option<String> }

#[derive(Serialize)]
pub struct Ami {
    id: String, pseudo: String, plateforme: String, etat: String,
    jeu: Option<String>, appid: Option<u32>, depuis: Option<u64>,
}

#[derive(Serialize)]
pub struct Amis { comptes: Vec<Compte>, amis: Vec<Ami> }

fn chemin_cle() -> PathBuf {
    maison().join(".config/grenos-console/steam-cle")
}

/// Le SteamID64 du dernier compte connecté sur ce PC.
fn steamid() -> Option<String> {
    let m = maison();
    for r in [".var/app/com.valvesoftware.Steam/.local/share/Steam", ".local/share/Steam", ".steam/steam"] {
        let Ok(texte) = fs::read_to_string(m.join(r).join("config/loginusers.vdf")) else { continue };
        // "7656…" { … "MostRecent" "1" … }
        let mut courant: Option<String> = None;
        for ligne in texte.lines().map(str::trim) {
            let l = ligne.trim_matches('"');
            if l.len() == 17 && l.chars().all(|c| c.is_ascii_digit()) { courant = Some(l.to_string()); }
            if ligne.starts_with("\"MostRecent\"") && ligne.ends_with("\"1\"") { return courant; }
        }
        if courant.is_some() { return courant; }
    }
    None
}

fn epic_connecte() -> bool {
    let m = maison();
    [".var/app/com.heroicgameslauncher.hgl/config/legendary/user.json", ".config/legendary/user.json",
     ".var/app/com.heroicgameslauncher.hgl/config/heroic/legendaryConfig/legendary/user.json", ".config/heroic/legendaryConfig/legendary/user.json"]
        .iter().any(|r| m.join(r).is_file())
        || m.join(".local/share/com.epicgames.eglv2").is_dir()
}

/// L'adresse (qui porte la clé) passe par l'entrée de curl, pas par sa ligne
/// de commande : `ps` ne la montre pas aux autres comptes.
fn api(url: &str) -> Option<serde_json::Value> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut enfant = Command::new("curl").args(["-fsSL", "--proto", "=https", "--max-time", "10", "-K", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    enfant.stdin.take()?.write_all(format!("url = \"{url}\"\n").as_bytes()).ok()?;
    let sortie = enfant.wait_with_output().ok()?;
    serde_json::from_slice(&sortie.stdout).ok()
}

fn amis_steam(cle: &str, id: &str) -> Option<Vec<Ami>> {
    let liste = api(&format!("https://api.steampowered.com/ISteamUser/GetFriendList/v1/?key={cle}&steamid={id}&relationship=friend"))?;
    let ids: Vec<String> = liste["friendslist"]["friends"].as_array()?.iter()
        .filter_map(|a| a["steamid"].as_str().map(String::from)).collect();
    let maintenant = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut amis = vec![];
    for paquet in ids.chunks(100) {
        let v = api(&format!("https://api.steampowered.com/ISteamUser/GetPlayerSummaries/v2/?key={cle}&steamids={}", paquet.join(",")))?;
        for j in v["response"]["players"].as_array().into_iter().flatten() {
            let etat_steam = j["personastate"].as_u64().unwrap_or(0);
            let jeu = j["gameextrainfo"].as_str().map(String::from);
            let etat = if jeu.is_some() { "jeu" } else { match etat_steam { 0 => "hors-ligne", 3 | 4 => "absent", _ => "en-ligne" } };
            let depuis = j["lastlogoff"].as_u64().filter(|_| etat == "hors-ligne").map(|t| maintenant.saturating_sub(t) / 60);
            amis.push(Ami {
                id: j["steamid"].as_str().unwrap_or("").into(),
                pseudo: j["personaname"].as_str().unwrap_or("?").into(),
                plateforme: "steam".into(), etat: etat.into(), jeu,
                appid: j["gameid"].as_str().and_then(|g| g.parse().ok()), depuis,
            });
        }
    }
    Some(amis)
}

#[tauri::command]
pub async fn console_amis() -> Amis {
    let mut comptes = vec![];
    let mut amis = vec![];
    match (steamid(), fs::read_to_string(chemin_cle()).ok().map(|c| c.trim().to_string())) {
        (None, _) => comptes.push(Compte { plateforme: "steam".into(), connecte: false, message: Some("Pas de compte Steam sur ce PC : ouvre Steam une fois et connecte-toi.".into()) }),
        (Some(_), None) => comptes.push(Compte { plateforme: "steam".into(), connecte: false, message: Some("Pour voir tes amis Steam : donne ta clé Web API de Steam (Réglages → Amis).".into()) }),
        (Some(id), Some(cle)) => match amis_steam(&cle, &id) {
            Some(a) => { amis.extend(a); comptes.push(Compte { plateforme: "steam".into(), connecte: true, message: None }); }
            None => comptes.push(Compte { plateforme: "steam".into(), connecte: false, message: Some("Steam ne répond pas, ou la clé est refusée.".into()) }),
        },
    }
    comptes.push(Compte { plateforme: "epic".into(), connecte: epic_connecte(),
        message: Some("Les amis Epic arrivent bientôt dans la Console.".into()) });
    Amis { comptes, amis }
}

/// Garder la clé Web API de Steam (32 caractères hexadécimaux), pour la
/// personne seule (0600).
#[tauri::command]
pub fn console_cle_steam(cle: String) -> Result<(), String> {
    let cle = cle.trim();
    if cle.len() != 32 || !cle.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Une clé Steam fait 32 caractères (chiffres et lettres A à F).".into());
    }
    let chemin = chemin_cle();
    fs::create_dir_all(chemin.parent().unwrap()).map_err(|e| e.to_string())?;
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    // Créé d'emblée en 0600 : jamais lisible par un autre compte, même un instant.
    let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&chemin).map_err(|e| e.to_string())?;
    fs::set_permissions(&chemin, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    f.write_all(cle.as_bytes()).map_err(|e| e.to_string())?;
    Ok(())
}
