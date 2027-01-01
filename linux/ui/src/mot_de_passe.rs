//! « Crée ton mot de passe » (1er janvier 2027), et ce que Réglages › Compte
//! partage avec lui.
//!
//! Un grenOS installé a toujours un mot de passe : sans lui, n'importe quel
//! programme de la session devenait administrateur. Les machines installées
//! avant n'en ont pas forcément : `grenos-exiger-mdp` ouvre cette page à la
//! session, et elle ne se ferme pas avant que ce soit fait — sauf si la
//! création échoue, où l'on propose « Plus tard ». Personne ne doit rester
//! bloqué devant elle.

use crate::systeme::{dire, identite, lire, privilegie, sortie, sur_cle};
use serde::Serialize;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Manager;

pub const PAGE: &str = "mot-de-passe";
const COMPTE: &str = "/usr/lib/grenos/grenos-compte";

/// La page peut se fermer : le mot de passe est créé, ou la création a échoué
/// et la personne a choisi « Plus tard ».
static LIBRE: AtomicBool = AtomicBool::new(false);
static ECHEC: AtomicBool = AtomicBool::new(false);

/// Faut-il retenir cette fenêtre ? (Alt+F4, la croix)
pub fn retient(etiquette: &str) -> bool {
    etiquette == PAGE && !LIBRE.load(Ordering::SeqCst)
}

/// Le compte de la session. Son vrai nom, et non celui de
/// /etc/grenos/identite : un second compte changerait le mot de passe du
/// premier.
pub fn login() -> String {
    let moi = sortie("id", &["-un"]).trim().to_string();
    if moi.is_empty() || moi == "root" { identite()["login"].clone() } else { moi }
}

/// Dans la ligne d'un groupe (« nom:x:990:lea,tom »), ce compte y est-il ?
fn est_membre(ligne: &str, compte: &str) -> bool {
    !compte.is_empty() && ligne.trim().split(':').nth(3).is_some_and(|m| m.split(',').any(|c| c == compte))
}

/// Un mot de passe est-il posé ? Ces deux groupes (un disque installé, la clé
/// d'essai) ne contiennent que les comptes qui n'en ont pas, et se lisent sans
/// droits.
pub fn protege(compte: &str) -> bool {
    !["grenos-sans-mdp", "grenos-cle"].iter().any(|g| est_membre(&sortie("getent", &["group", g]), compte))
}

/// La session s'ouvre-t-elle sans le demander ? LightDM lit ce fichier en dernier.
fn ouverture_auto_de(texte: &str, compte: &str) -> bool {
    texte.lines().filter_map(|l| l.trim().strip_prefix("autologin-user=")).next_back() == Some(compte)
}

pub fn ouverture_auto(compte: &str) -> bool {
    ouverture_auto_de(&lire("/etc/lightdm/lightdm.conf"), compte)
}

/// Ce qui ne peut pas servir. Pas de longueur minimale : Grenofar, le
/// 20 novembre, « que le seul message qui dit non soit l'incohérence entre
/// les deux ». Le reste est ce que `chpasswd` ne sait pas recevoir.
pub fn refus(mot: &str, confirme: &str) -> Option<&'static str> {
    if mot.is_empty() {
        return Some("Tape un mot de passe.");
    }
    if mot != confirme {
        return Some("Les deux mots de passe ne sont pas identiques.");
    }
    if mot.chars().any(char::is_control) || mot.chars().count() > 256 {
        return Some("Ce mot de passe contient un signe qui ne se tape pas, ou il est trop long.");
    }
    None
}

pub fn en_root(arguments: &[&str], entree: &str) -> Result<(), String> {
    let p = privilegie();
    let mut c = Command::new(&p[0]);
    c.args(&p[1..]).arg(COMPTE).args(arguments).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut enfant = c.spawn().map_err(|e| e.to_string())?;
    if let Some(mut e) = enfant.stdin.take() {
        let _ = e.write_all(entree.as_bytes());
    }
    let fin = enfant.wait_with_output().map_err(|e| e.to_string())?;
    if fin.status.success() {
        Ok(())
    } else {
        let t = String::from_utf8_lossy(&fin.stderr).trim().to_string();
        Err(if t.is_empty() { "Le système a refusé.".into() } else { t })
    }
}

pub fn mot_ouverture(auto: bool) -> &'static str {
    if auto { "auto" } else { "demander" }
}

#[derive(Serialize)]
pub struct Etat { nom: String, adresse: String, auto: bool, protege: bool }

#[tauri::command]
pub async fn mdp_etat() -> Etat {
    let compte = login();
    let id = identite();
    let nom = id["nom"].split_whitespace().next().unwrap_or("").to_string();
    Etat { nom, adresse: crate::systeme::adresse(), auto: ouverture_auto(&compte), protege: sur_cle() || protege(&compte) }
}

#[tauri::command]
pub async fn mdp_creer(mot: String, confirme: String, auto: bool) -> Result<(), String> {
    if let Some(souci) = refus(&mot, &confirme) {
        return Err(souci.into());
    }
    match en_root(&["definir", &login(), mot_ouverture(auto)], &format!("{mot}\n")) {
        Ok(()) => {
            LIBRE.store(true, Ordering::SeqCst);
            dire("mot de passe : cree, l administration le demande");
            Ok(())
        }
        Err(e) => {
            ECHEC.store(true, Ordering::SeqCst);
            // Jamais le mot, seulement la raison.
            dire("mot de passe : la creation a echoue");
            Err(format!("Le mot de passe n'a pas pu être créé. {e}"))
        }
    }
}

/// « Plus tard » : seulement après un échec. La session suivante redemande.
#[tauri::command]
pub async fn mdp_plus_tard() -> Result<(), String> {
    if !ECHEC.load(Ordering::SeqCst) {
        return Err("Crée d'abord ton mot de passe.".into());
    }
    let dossier = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    std::fs::write(format!("{dossier}/grenos-mdp-plus-tard"), "").map_err(|e| e.to_string())?;
    LIBRE.store(true, Ordering::SeqCst);
    dire("mot de passe : remis a la prochaine session");
    Ok(())
}

#[tauri::command]
pub fn mdp_fermer(app: tauri::AppHandle) {
    if let (true, Some(f)) = (LIBRE.load(Ordering::SeqCst), app.get_webview_window(PAGE)) {
        let _ = f.destroy();
        LIBRE.store(false, Ordering::SeqCst);
        ECHEC.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn le_groupe_dit_qui_n_a_pas_de_mot_de_passe() {
        assert!(est_membre("grenos-sans-mdp:x:990:tom,lea\n", "lea"));
        assert!(!est_membre("grenos-sans-mdp:x:990:\n", "lea"));
        assert!(!est_membre("", "lea"), "pas de groupe : rien à exiger");
        assert!(!est_membre("grenos-sans-mdp:x:990:leandre", "lea"), "un nom qui commence pareil");
        assert!(!est_membre("grenos-sans-mdp:x:990:", ""), "un compte inconnu n'est pas « sans mot de passe »");
    }

    #[test]
    fn l_ouverture_se_lit_dans_lightdm() {
        let auto = "[Seat:*]\nautologin-user=lea\nautologin-user-timeout=0\nuser-session=grenos\n";
        assert!(ouverture_auto_de(auto, "lea"));
        assert!(!ouverture_auto_de(auto, "tom"));
        assert!(!ouverture_auto_de("[Seat:*]\nuser-session=grenos\n", "lea"));
        assert!(!ouverture_auto_de("autologin-user=lea\nautologin-user=\n", "lea"), "la dernière ligne décide");
    }

    #[test]
    fn seuls_le_vide_et_l_incoherence_sont_refuses() {
        assert!(refus("", "").is_some() && refus("a", "b").is_some());
        for bon in ["a", "1234", "mot : avec deux-points", "é à ç $HOME `ls` \"'\\", " espaces "] {
            assert_eq!(refus(bon, bon), None, "{bon}");
        }
        for mauvais in ["a\nroot:x", "a\rb", "a\0b"] {
            assert!(refus(mauvais, mauvais).is_some());
        }
        assert!(refus(&"x".repeat(257), &"x".repeat(257)).is_some());
    }

    #[test]
    fn elle_ne_se_ferme_pas_avant() {
        assert!(retient(PAGE) && !retient("reglages"));
        LIBRE.store(true, Ordering::SeqCst);
        assert!(!retient(PAGE));
        LIBRE.store(false, Ordering::SeqCst);
    }
}
