//! Paramètres → Mode jeu : installer grenOS Console, l'ouvrir, choisir sur
//! quoi le PC démarre, la mettre à jour, la désinstaller.
//!
//! C'est le SEUL morceau de la Console livré avec grenOS. Tant que personne
//! ne clique « Installer », rien n'est téléchargé ni posé. Le paquet
//! (grenos-console_<v>_amd64.deb) vient des versions publiées du dépôt
//! GitHub de grenOS — étiquette « console-v<v> », avec son SHA256SUMS — et
//! de nulle part ailleurs : grenos-mode-jeu-paquet s'en charge, en
//! administrateur. Voir linux/console/README.md.

use crate::systeme::{dire, privilegie, sortie};
use serde::Serialize;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tauri::Emitter;

const DEPOT: &str = "Grenofar/grenOS";
const PROGRAMME: &str = "/usr/bin/grenos-console";
const PAQUET: &str = "/usr/lib/grenos/grenos-mode-jeu-paquet";

fn maison() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/root".into()))
}

fn version_saine(v: &str) -> bool {
    let p: Vec<&str> = v.split('.').collect();
    p.len() == 3 && p.iter().all(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_digit()))
}

fn plus_recente(a: &str, b: &str) -> bool {
    let n = |v: &str| v.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    n(a) > n(b)
}

/// La dernière « console-v… » publiée sur GitHub.
fn derniere_version() -> Result<String, String> {
    let texte = sortie("curl", &["-fsSL", "--proto", "=https", "--max-time", "15", "-H", "Accept: application/vnd.github+json",
        &format!("https://api.github.com/repos/{DEPOT}/releases?per_page=40")]);
    let v: serde_json::Value = serde_json::from_str(&texte).map_err(|_| "GitHub ne répond pas. Vérifie la connexion.".to_string())?;
    v.as_array().into_iter().flatten()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter_map(|r| r["tag_name"].as_str()?.strip_prefix("console-v").map(String::from))
        .find(|v| version_saine(v))
        .ok_or_else(|| "grenOS Console n'est pas encore publiée sur GitHub.".into())
}

fn version_installee() -> Option<String> {
    let s = sortie("dpkg-query", &["-W", "-f=${Status} ${Version}", "grenos-console"]);
    s.starts_with("install ok installed").then(|| s.rsplit(' ').next().unwrap_or("").to_string()).filter(|v| !v.is_empty())
}

fn fichier_demarrage() -> PathBuf {
    maison().join(".config/grenos/demarrage")
}

#[derive(Serialize)]
pub struct Etat { installe: bool, version: Option<String>, disponible: Option<String>, demarrage: String, message: Option<String> }

#[tauri::command]
pub async fn mode_jeu_etat(en_ligne: bool) -> Etat {
    let version = version_installee();
    let (disponible, message) = if en_ligne {
        match derniere_version() {
            // Plus récente que l'installée, ou rien à proposer (la même version).
            Ok(d) => (Some(match &version { Some(v) if !plus_recente(&d, v) => v.clone(), _ => d }), None),
            Err(e) => (None, Some(e)),
        }
    } else { (None, None) };
    let console = fs::read_to_string(fichier_demarrage()).map(|t| t.trim() == "console").unwrap_or(false);
    Etat { installe: version.is_some() && Path::new(PROGRAMME).is_file(), version, disponible, demarrage: if console { "console" } else { "grenos" }.into(), message }
}

#[derive(Serialize, Clone)]
struct Avance { part: u32, texte: String, fin: bool, bien: bool }

fn avancer(app: &tauri::AppHandle, part: u32, texte: &str) {
    let _ = app.emit("mode-jeu", Avance { part, texte: texte.into(), fin: false, bien: false });
}

/// Ce qu'une ligne de grenos-mode-jeu-paquet veut dire.
#[derive(Debug, PartialEq)]
enum Ligne { Etape(u32, String), Fin(bool, String), Autre }

fn lire_ligne(l: &str) -> Ligne {
    let coupe = |r: &str| r.split_once(' ').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((r.to_string(), String::new()));
    if let Some(r) = l.strip_prefix("@etape ") {
        let (p, t) = coupe(r);
        return Ligne::Etape(p.parse().unwrap_or(0).min(100), t);
    }
    if let Some(r) = l.strip_prefix("@fin ") {
        let (v, t) = coupe(r);
        return Ligne::Fin(v == "ok", t);
    }
    Ligne::Autre
}

/// Installer (ou mettre à jour) : la dernière version publiée. C'est
/// grenos-mode-jeu-paquet, en administrateur, qui télécharge, vérifie et
/// installe. La fenêtre ne lui donne aucun fichier : elle gardait le paquet
/// dans le dossier de la personne, où un autre programme pouvait l'échanger
/// entre la vérification et l'installation (26 décembre).
#[tauri::command]
pub fn mode_jeu_installer(app: tauri::AppHandle) -> Result<(), String> {
    std::thread::spawn(move || {
        avancer(&app, 1, "Le mot de passe administrateur peut être demandé.");
        let p = privilegie();
        let mut fin = None;
        if let Ok(mut e) = Command::new(&p[0]).args(&p[1..]).args([PAQUET, "installer"])
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
        {
            for l in e.stdout.take().into_iter().flat_map(|s| BufReader::new(s).lines()).map_while(Result::ok) {
                match lire_ligne(&l) {
                    Ligne::Etape(part, texte) => avancer(&app, part, &texte),
                    Ligne::Fin(bien, texte) => fin = Some((bien, texte)),
                    Ligne::Autre => {}
                }
            }
            let _ = e.wait();
        }
        let (bien, texte) = fin.unwrap_or((false, "L'installation a été refusée ou a échoué : rien n'a changé.".into()));
        dire(&format!("mode jeu : {texte}"));
        let _ = app.emit("mode-jeu", Avance { part: 100, texte, fin: true, bien });
    });
    Ok(())
}

/// Désinstaller : le paquet (ses scripts rendent les ports USB et effacent
/// ce qu'il a créé), puis ce que la Console a laissé dans le dossier
/// personnel. Le PC est comme avant l'installation.
#[tauri::command]
pub async fn mode_jeu_desinstaller() -> Result<String, String> {
    let p = privilegie();
    let ok = Command::new(&p[0]).args(&p[1..]).args(["apt-get", "purge", "-y", "grenos-console"])
        .stdin(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
    if !ok {
        return Err("La désinstallation a été refusée ou a échoué : rien n'a changé.".into());
    }
    let m = maison();
    for t in [".local/share/fr.grenos.console", ".cache/fr.grenos.console", ".cache/grenos/console", ".config/grenos-console", ".config/grenos/demarrage"] {
        let t = m.join(t);
        let _ = if t.is_dir() { fs::remove_dir_all(&t) } else { fs::remove_file(&t) };
    }
    dire("mode jeu : désinstallé");
    Ok("grenOS Console est désinstallée : le PC est comme avant.".into())
}

/// Au démarrage : « grenos » (le bureau) ou « console ». grenos-session lit
/// ~/.config/grenos/demarrage, et ne fait rien si la Console n'est pas là.
#[tauri::command]
pub fn mode_jeu_demarrage(choix: String) -> Result<(), String> {
    let f = fichier_demarrage();
    let fait = match choix.as_str() {
        "console" => {
            fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
            fs::write(&f, "console\n").map_err(|e| e.to_string())
        }
        "grenos" => { let _ = fs::remove_file(&f); Ok(()) }
        _ => Err("choix inconnu".into()),
    };
    // La Console a son écran de connexion, à la manette : il va avec ce choix.
    const CONNEXION: &str = "/usr/lib/grenos-console/connexion-choix";
    if fait.is_ok() && Path::new(CONNEXION).is_file() {
        crate::systeme::detacher("pkexec", &[CONNEXION, if choix == "console" { "activer" } else { "desactiver" }])?;
    }
    fait
}

/// Passer à la Console, maintenant.
#[tauri::command]
pub fn mode_jeu_ouvrir() -> Result<(), String> {
    if !Path::new(PROGRAMME).is_file() {
        return Err("grenOS Console n'est pas installée.".into());
    }
    crate::systeme::detacher(PROGRAMME, &[])
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn les_lignes_du_programme() {
        assert_eq!(lire_ligne("@etape 65 Vérification du fichier…"), Ligne::Etape(65, "Vérification du fichier…".into()));
        assert_eq!(lire_ligne("@fin ok grenOS Console 0.7.0 est installée."), Ligne::Fin(true, "grenOS Console 0.7.0 est installée.".into()));
        assert_eq!(lire_ligne("@fin echec Vérifie la connexion."), Ligne::Fin(false, "Vérifie la connexion.".into()));
        assert_eq!(lire_ligne("Réception de :1 http://…"), Ligne::Autre);
    }

    #[test]
    fn versions() {
        assert!(version_saine("0.2.0"));
        assert!(!version_saine("v0.2.0"));
        assert!(plus_recente("0.3.0", "0.2.9"));
        assert!(!plus_recente("0.2.0", "0.2.0"));
    }
}
