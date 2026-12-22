//! Le navigateur de la Console : une page web en plein écran, à la manette.
//!
//! Une deuxième fenêtre (« navigateur ») ouvre l'adresse choisie dans la
//! Console. Tant qu'elle a le focus, manette.rs fait de la manette une souris :
//!   stick gauche  la souris          A  cliquer
//!   stick droit   défiler            B  page précédente
//!   Y  écrire (le clavier virtuel de la Console, le texte arrive dans le champ)
//!   X  recharger                     Xbox ou ☰  revenir à la Console
//! La souris passe par xdotool (dans grenOS) ; le texte, par la page elle-même
//! (insertText), qui ne dépend pas de la disposition du clavier.

use crate::systeme::dire;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

fn adresse_saine(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://")) && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[tauri::command]
pub fn console_navigateur(app: tauri::AppHandle, url: String) -> Result<(), String> {
    if !adresse_saine(&url) {
        return Err("Adresse refusée.".into());
    }
    let cible: tauri::Url = url.parse().map_err(|_| "Adresse refusée.".to_string())?;
    if let Some(f) = app.get_webview_window("navigateur") {
        let _ = f.navigate(cible);
        let _ = f.show();
        let _ = f.set_focus();
    } else {
        let f = WebviewWindowBuilder::new(&app, "navigateur", WebviewUrl::External(cible))
            .title("grenOS Console — navigateur")
            .fullscreen(true)
            .decorations(false)
            .build()
            .map_err(|e| e.to_string())?;
        let _ = f.set_focus();
    }
    if let Some(c) = app.get_webview_window("console") {
        let _ = c.hide();
    }
    dire("navigateur ouvert");
    Ok(())
}

/// retour | avant | recharger | fermer | texte (avec `texte`).
#[tauri::command]
pub fn console_navigateur_action(app: tauri::AppHandle, action: String, texte: Option<String>) -> Result<(), String> {
    let Some(f) = app.get_webview_window("navigateur") else { return Err("Pas de navigateur ouvert.".into()) };
    match action.as_str() {
        "retour" => f.eval("history.back()").map_err(|e| e.to_string()),
        "avant" => f.eval("history.forward()").map_err(|e| e.to_string()),
        "recharger" => f.eval("location.reload()").map_err(|e| e.to_string()),
        "fermer" => {
            let _ = f.close();
            crate::montrer(&app);
            Ok(())
        }
        "texte" => {
            let t = serde_json::to_string(&texte.unwrap_or_default()).map_err(|e| e.to_string())?;
            let _ = f.show();
            let _ = f.set_focus();
            f.eval(&format!("document.execCommand('insertText', false, {t})")).map_err(|e| e.to_string())
        }
        _ => Err("action inconnue".into()),
    }
}

/// Le navigateur a-t-il le focus ? (manette.rs en fait alors une souris.)
pub fn actif(app: &tauri::AppHandle) -> bool {
    app.get_webview_window("navigateur").and_then(|w| w.is_focused().ok()).unwrap_or(false)
}

#[cfg(test)]
mod essais {
    #[test]
    fn adresses() {
        assert!(super::adresse_saine("https://www.youtube.com"));
        assert!(!super::adresse_saine("file:///etc/passwd"));
        assert!(!super::adresse_saine("https://a b"));
    }
}
