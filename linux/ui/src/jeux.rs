//! Jeux : ce que la machine sait faire, ce qu'il lui manque, et la vérité sur
//! chaque jeu demandé — celui qui marche, et celui qui ne marche pas, avec le
//! chemin qui, lui, marche.
//!
//! Repris de `grenos-jeux` (Python) le 18 novembre. La lecture (Vulkan, pilote,
//! GameMode, Steam) reste `jeux.py`, par le pont : elle est exercée par nos
//! essais. Les lignes série sont celles du Python, au mot près.

use crate::pont;
use crate::systeme::{detacher, dire};
use serde_json::{json, Value};

#[tauri::command]
pub async fn jeux_vue() -> Result<Value, String> {
    let v = pont::appeler("jeux_vue", json!({}))?;
    let titres = v["jeux"].as_array().map(|j| j.len()).unwrap_or(0);
    dire(&format!("jeux ouvert, {titres} titres, 3D {}", if v["vulkan"] == true { "oui" } else { "non" }));
    dire(&format!(
        "rocket league : epic {}, steam {}",
        if v["heroic_pose"] == true { "pose" } else { "a installer" },
        if v["rocket_prete"] == true { "regle" } else { "a regler" }
    ));
    Ok(v)
}

#[tauri::command]
pub async fn jeux_paquet_nvidia() -> Result<String, String> {
    Ok(pont::appeler("jeux_paquet_nvidia", json!({}))?["paquet"].as_str().unwrap_or("nvidia-driver").to_string())
}

/// « steam » (à installer), « jamais » (jamais lancé), « ouvert » (à fermer),
/// « illisible », ou "" : Proton Experimental est réglé.
#[tauri::command]
pub async fn jeux_preparer_rocket() -> Result<String, String> {
    let manque = pont::appeler("jeux_preparer_rocket", json!({}))?["manque"].as_str().unwrap_or("").to_string();
    if manque.is_empty() {
        let _ = detacher("xdg-open", &["steam://store/252950"]);
    } else if manque == "jamais" {
        let _ = detacher("xdg-open", &["steam://open/main"]);
    }
    Ok(manque)
}

/// « chromium » (à installer d'abord), ou "" : posé sur le bureau et au menu.
#[tauri::command]
pub async fn jeux_poser_fortnite() -> Result<String, String> {
    Ok(pont::appeler("jeux_poser_fortnite", json!({}))?["manque"].as_str().unwrap_or("").to_string())
}

/// Le service d'Easy Anti-Cheat et les réglages de démarrage que Fortnite
/// exige, posés en root par `grenos-anti-triche` (mot de passe demandé par
/// polkit). Rendu : le nouvel état, ou l'erreur telle quelle.
#[tauri::command]
pub async fn jeux_preparer_fortnite() -> Result<Value, String> {
    let sortie = tauri::async_runtime::spawn_blocking(|| {
        std::process::Command::new("pkexec").args(["/usr/lib/grenos/grenos-anti-triche", "preparer"]).output()
    }).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    if !sortie.status.success() {
        let erreur = String::from_utf8_lossy(&sortie.stderr).trim().to_string();
        dire(&format!("fortnite : preparation refusee ({})", sortie.status.code().unwrap_or(-1)));
        // 126 et 127 : la personne a fermé la demande de mot de passe.
        return Err(if matches!(sortie.status.code(), Some(126 | 127)) { "annule".into() } else { erreur });
    }
    dire("fortnite : anti-triche prepare");
    pont::appeler("jeux_vue", json!({})).map(|v| v["anti_triche"].clone())
}

/// Redémarrer droit dans les réglages du BIOS, pour allumer ce que
/// l'anti-triche demande (mot de passe demandé par polkit).
#[tauri::command]
pub async fn jeux_redemarrer_bios() -> Result<(), String> {
    let sortie = tauri::async_runtime::spawn_blocking(|| {
        std::process::Command::new("pkexec").args(["/usr/lib/grenos/grenos-anti-triche", "bios"]).output()
    }).await.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    if sortie.status.success() { return Ok(()); }
    dire(&format!("fortnite : entree dans le BIOS refusee ({})", sortie.status.code().unwrap_or(-1)));
    Err(if matches!(sortie.status.code(), Some(126 | 127)) { "annule".into() } else { String::from_utf8_lossy(&sortie.stderr).trim().to_string() })
}

/// Le mode de rendu de Fortnite, changé sans ouvrir le jeu (grenos-fortnite) :
/// en DirectX 12, il peut se fermer avant qu'on atteigne ses réglages.
#[tauri::command]
pub async fn jeux_fortnite_mode(mode: String) -> Result<String, String> {
    if !["performance", "dx12"].contains(&mode.as_str()) {
        return Err("mode inconnu".into());
    }
    let r = std::process::Command::new("grenos-fortnite").arg(&mode).output().map_err(|e| e.to_string())?;
    dire(&format!("fortnite : mode {mode} {}", if r.status.success() { "pose" } else { "refuse" }));
    if r.status.success() { Ok(String::from_utf8_lossy(&r.stdout).trim().to_string()) } else { Err(String::from_utf8_lossy(&r.stderr).trim().to_string()) }
}

/// Les gestes « ouvrir » de la page, par clé : jamais une commande libre.
fn geste(cle: &str) -> Option<(&'static str, &'static [&'static str])> {
    Some(match cle {
        "heroic" => ("flatpak", &["run", "com.heroicgameslauncher.hgl"]),
        "epic" => ("xdg-open", &["https://store.epicgames.com/p/rocket-league"]),
        "rocket" => ("xdg-open", &["steam://store/252950"]),
        "roblox" => ("flatpak", &["run", "org.vinegarhq.Sober"]),
        "roblox-site" => ("xdg-open", &["https://sober.vinegarhq.org"]),
        "fortnite" => ("gtk-launch", &["grenos-fortnite"]),
        // Fortnite par le lanceur Epic officiel (son anti-triche ne connaît que lui).
        "fortnite-jouer" => ("EpicGamesLauncher", &["com.epicgames.launcher://apps/fn%3A4fe75bbc5a674f4f9b356b5c90567da5%3AFortnite?action=launch&silent=true"]),
        "epic-lanceur" => ("EpicGamesLauncher", &[]),
        "fortnite-aide" => ("xdg-open", &["https://grenos.vercel.app/corrfortnite"]),
        "fortnite-epic" => ("xdg-open", &["https://store.epicgames.com/p/fortnite"]),
        _ => return None,
    })
}

#[tauri::command]
pub fn jeux_ouvrir(cle: String) -> Result<(), String> {
    let (programme, arguments) = geste(&cle).ok_or("geste inconnu")?;
    detacher(programme, arguments)
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn gestes_connus_seulement() {
        for c in ["heroic", "epic", "rocket", "roblox", "roblox-site", "fortnite", "fortnite-jouer", "epic-lanceur", "fortnite-epic", "fortnite-aide"] {
            assert!(geste(c).is_some(), "{c}");
        }
        assert!(geste("sh").is_none());
    }
}
