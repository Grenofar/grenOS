//! GrenLink : la fenêtre du compagnon iPhone (16 décembre).
//!
//! Le service (`/usr/lib/grenos/grenos-grenlink`, linux/outils) fait tout le
//! travail et garde les réglages ; la fenêtre ne fait que lui demander son
//! état, un code d'appairage, ou de changer un interrupteur. Le réveil à
//! distance et Claude sont désactivés tant que la personne ne les allume pas
//! ici.

use serde_json::Value;
use std::process::Command;

const SERVICE: &str = "/usr/lib/grenos/grenos-grenlink";

fn service() -> String {
    std::env::var("GRENOS_GRENLINK").unwrap_or_else(|_| SERVICE.into())
}

async fn appeler(arguments: Vec<String>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let sortie = Command::new(service()).args(&arguments).output().map_err(|e| format!("grenos-grenlink : {e}"))?;
        let v: Value = serde_json::from_slice(&sortie.stdout).map_err(|_| "GrenLink n'a pas répondu.".to_string())?;
        match v.get("erreur").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn grenlink_etat() -> Result<Value, String> {
    appeler(vec!["etat".into()]).await
}

#[tauri::command]
pub async fn grenlink_code() -> Result<Value, String> {
    appeler(vec!["code".into()]).await
}

#[tauri::command]
pub async fn grenlink_regler(cle: String, valeur: String) -> Result<Value, String> {
    const CLES: &[&str] = &["actif", "tous", "claude", "claude_mode", "reveil", "oublier"];
    if !CLES.contains(&cle.as_str()) {
        return Err("réglage inconnu".into());
    }
    appeler(vec!["regler".into(), cle, valeur]).await
}

/// Le dossier des fichiers reçus, dans l'explorateur.
#[tauri::command]
pub async fn grenlink_dossier() -> Result<(), String> {
    let etat = appeler(vec!["etat".into()]).await?;
    let dossier = etat.get("dossier").and_then(Value::as_str).unwrap_or("").to_string();
    let _ = std::fs::create_dir_all(&dossier);
    crate::systeme::detacher("grenos-fichiers", &[&dossier])
}

/// Connecter Claude Code : un terminal avec `claude auth login`, où la
/// personne suit la connexion elle-même (navigateur, code).
#[tauri::command]
pub async fn grenlink_connecter_claude() -> Result<(), String> {
    let etat = appeler(vec!["etat".into()]).await?;
    let programme = etat.get("claudeProgramme").and_then(Value::as_str).ok_or("Claude Code n'est pas installé.")?.to_string();
    crate::systeme::detacher("x-terminal-emulator", &["-e", &programme, "auth", "login"])
}
