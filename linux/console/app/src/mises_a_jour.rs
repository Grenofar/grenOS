//! Réglages → Mises à jour : grenOS et la Console, d'un seul bouton.
//!
//! grenOS se met à jour comme depuis le bureau (`linux/ui/src/maj.rs`, inclus
//! tel quel) : grenos-maj-verif compte, sans mot de passe ;
//! grenos-maj-preparer télécharge et arme l'installation au redémarrage. La
//! Console a son paquet à elle, sur GitHub. `systeme/maj-tout` fait les deux
//! avec une seule demande d'autorisation.

use crate::maj;
use crate::systeme::{dire, privilegie};
use serde::Serialize;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Emitter, State};

const AIDE: &str = "/usr/lib/grenos-console/maj-tout";
static EN_COURS: AtomicBool = AtomicBool::new(false);

#[derive(Serialize)]
pub struct Vue {
    version: String,
    /// La version de la Console à installer, s'il y en a une.
    console: Option<String>,
    /// GitHub a répondu : sans réponse, on ne dit pas « à jour ».
    console_connue: bool,
    /// La vue de maj.rs : disponibles, flatpak, arme, nouveautes_a_venir…
    grenos: serde_json::Value,
}

/// L'état des deux. `chercher` interroge GitHub et les dépôts (cela peut durer :
/// en mode « Automatiques », grenOS télécharge déjà) ; sinon on lit seulement
/// ce que la recherche du démarrage a trouvé.
#[tauri::command]
pub async fn console_maj_etat(etat: State<'_, maj::Etat>, chercher: bool) -> Result<Vue, String> {
    let derniere = if chercher {
        tauri::async_runtime::spawn_blocking(|| {
            let grenos = std::thread::spawn(|| crate::systeme::reussit("systemctl", &["--no-ask-password", "start", "grenos-maj-verif.service"]));
            let v = crate::console::derniere_version();
            if !grenos.join().unwrap_or(false) { dire("mise à jour : la recherche de grenOS n'a pas abouti"); }
            Some(v)
        }).await.map_err(|e| e.to_string())?
    } else { None };
    let grenos = serde_json::to_value(maj::maj_etat(etat).await?).map_err(|e| e.to_string())?;
    let connue = matches!(derniere, Some(Ok(_)));
    let console = derniere.and_then(Result::ok).filter(|v| crate::console::plus_recente(v, crate::console::VERSION));
    Ok(Vue { version: crate::console::VERSION.into(), console, console_connue: connue, grenos })
}

#[derive(Serialize, Clone, Default, Debug, PartialEq)]
struct Bilan {
    /// None : la Console n'était pas à mettre à jour.
    console: Option<bool>,
    /// La version de la Console installée, ou manquée.
    version: Option<String>,
    grenos: bool,
    texte: String,
}

#[derive(Serialize, Clone)]
struct Avance { part: u32, texte: String }

/// Une ligne de `maj-tout` ; rend l'avancée à montrer, s'il y en a une.
fn ligne(bilan: &mut Bilan, l: &str) -> Option<(u32, String)> {
    if let Some(r) = l.strip_prefix("@etape ") {
        let (p, texte) = r.split_once(' ').unwrap_or((r, ""));
        return Some((p.parse().unwrap_or(0).min(100), texte.into()));
    }
    if let Some(r) = l.strip_prefix("@console ") { bilan.console = Some(r.trim() == "ok"); }
    if let Some(r) = l.strip_prefix("@fin ") {
        let (verdict, texte) = r.split_once(' ').unwrap_or((r, ""));
        bilan.grenos = verdict == "ok";
        bilan.texte = texte.into();
    }
    None
}

/// Tout mettre à jour. La version de la Console est redemandée ici : grenOS a pu
/// trouver sa mise à jour au démarrage sans que personne ait cherché la sienne.
#[tauri::command]
pub fn console_maj_tout(app: tauri::AppHandle) -> Result<(), String> {
    if EN_COURS.swap(true, Ordering::SeqCst) { return Err("Une mise à jour est déjà en cours.".into()); }
    std::thread::spawn(move || {
        let bilan = tout(&app);
        dire(&format!("mise à jour : {bilan:?}"));
        EN_COURS.store(false, Ordering::SeqCst);
        let _ = app.emit("maj-tout-fin", bilan);
    });
    Ok(())
}

fn tout(app: &tauri::AppHandle) -> Bilan {
    let avancer = |part: u32, texte: &str| { let _ = app.emit("maj-tout-avance", Avance { part, texte: texte.into() }); };
    let mut bilan = Bilan::default();
    // Un téléchargement manqué n'empêche pas grenOS de se mettre à jour.
    bilan.version = crate::console::derniere_version().ok().filter(|v| crate::console::plus_recente(v, crate::console::VERSION));
    let paquet = if bilan.version.is_some() {
        match crate::console::telecharger(&|_, t| avancer(2, t)) {
            Ok(p) => Some(p),
            Err(e) => { dire(&format!("mise à jour : {e}")); bilan.console = Some(false); None }
        }
    } else { None };
    avancer(5, "Autorisation…");
    let p = privilegie();
    let mut c = Command::new(&p[0]);
    c.args(&p[1..]).arg(AIDE);
    if let Some((deb, somme)) = &paquet { c.arg(deb).arg(somme); }
    let enfant = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let code = match enfant {
        Ok(mut e) => {
            if let Some(s) = e.stdout.take() {
                for l in BufReader::new(s).lines().map_while(Result::ok) {
                    if let Some((part, texte)) = ligne(&mut bilan, &l) { avancer(5 + part * 95 / 100, &texte); }
                }
            }
            e.wait().map(|s| s.success()).unwrap_or(false)
        }
        Err(_) => false,
    };
    if let Some((deb, _)) = &paquet {
        let _ = std::fs::remove_file(deb);
        if bilan.console.is_none() { bilan.console = Some(false); }
    }
    if bilan.texte.is_empty() {
        bilan.texte = if code { "La mise à jour s'est arrêtée sans rien dire.".into() }
            else { "L'autorisation a été refusée, ou la mise à jour a échoué.".into() };
    }
    bilan
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_lignes_de_l_aide_font_le_bilan() {
        let mut b = Bilan::default();
        assert_eq!(ligne(&mut b, "@etape 22 12 paquet(s) à télécharger…"), Some((22, "12 paquet(s) à télécharger…".into())));
        assert_eq!(ligne(&mut b, "Réception de :1 http://…"), None);
        assert_eq!(b, Bilan::default(), "le détail d'apt ne change rien");
        ligne(&mut b, "@console ok");
        ligne(&mut b, "@fin ok 12 paquet(s) prêt(s). Redémarre pour les installer.");
        assert_eq!((b.console, b.grenos), (Some(true), true));
        assert!(b.texte.starts_with("12 paquet"));
        ligne(&mut b, "@fin echec Les dépôts n'ont pas pu être lus.");
        assert!(!b.grenos);
    }
}
