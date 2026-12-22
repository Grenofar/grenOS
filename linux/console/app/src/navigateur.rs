//! Le navigateur de la Console : une page web en plein écran (WebKit), pour
//! qui n'a pas choisi d'autre navigateur, et pour l'interface télé de
//! YouTube. La manette y est une souris (pointeur.rs) ; la page reste ouverte
//! quand on revient à la Console, pour écouter une vidéo en jouant.
//!
//! Cette fenêtre montre des pages du web : elle n'a AUCUN accès à Tauri
//! (capabilities/default.json ne nomme que « console » et « clavier »).

use crate::systeme::dire;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

/// Ce que YouTube attend pour montrer son interface de télé.
const TELE: &str = "Mozilla/5.0 (SMART-TV; Linux; Tizen 6.0) AppleWebKit/537.36 (KHTML, like Gecko) 85.0.4183.93/6.0 TV Safari/537.36";

pub fn ouvrir(app: &tauri::AppHandle, url: &str, tele: bool) -> Result<(), String> {
    let cible: tauri::Url = url.parse().map_err(|_| "Adresse refusée.".to_string())?;
    // L'interface télé change la façon dont la fenêtre se présente : chacune la sienne.
    let nom = if tele { "tele" } else { "navigateur" };
    if let Some(f) = app.get_webview_window(nom) {
        if !tele { f.navigate(cible).map_err(|e| e.to_string())?; }
        let _ = f.show();
        let _ = f.set_focus();
    } else {
        let mut b = WebviewWindowBuilder::new(app, nom, WebviewUrl::External(cible))
            .title(if tele { "YouTube" } else { "grenOS Console — navigateur" })
            .fullscreen(true)
            .decorations(false);
        if tele { b = b.user_agent(TELE); }
        let f = b.build().map_err(|e| e.to_string())?;
        let _ = f.set_focus();
    }
    crate::applis::passer_en_souris(app);
    dire(&format!("{nom} ouvert"));
    Ok(())
}

fn devant(app: &tauri::AppHandle) -> Option<tauri::WebviewWindow> {
    ["navigateur", "tele"].iter().filter_map(|n| app.get_webview_window(n)).find(|f| f.is_focused().unwrap_or(false))
}

/// L'interface télé a l'écran : elle se pilote aux flèches, A y vaut Entrée.
pub fn tele(app: &tauri::AppHandle) -> bool {
    devant(app).is_some_and(|f| f.label() == "tele")
}

/// B : la page d'avant. Faux si ce n'est pas notre navigateur qui a l'écran.
pub fn page_precedente(app: &tauri::AppHandle) -> bool {
    match devant(app) {
        // La télé de YouTube revient en arrière avec Échap, pas avec l'historique.
        Some(f) if f.label() == "tele" => { crate::pointeur::envoyer(crate::pointeur::Ordre::Touche("echap".into())); true }
        Some(f) => f.eval("history.back()").is_ok(),
        None => false,
    }
}

/// Une page est-elle restée ouverte derrière la Console ?
#[tauri::command]
pub fn console_page_ouverte(app: tauri::AppHandle) -> bool {
    ["navigateur", "tele"].iter().any(|n| app.get_webview_window(n).is_some())
}

#[tauri::command]
pub fn console_page_reprendre(app: tauri::AppHandle) -> Result<(), String> {
    let f = ["navigateur", "tele"].iter().find_map(|n| app.get_webview_window(n)).ok_or("Aucune page ouverte.")?;
    let _ = f.show();
    let _ = f.set_focus();
    crate::applis::passer_en_souris(&app);
    Ok(())
}

#[tauri::command]
pub fn console_page_fermer(app: tauri::AppHandle) {
    for n in ["navigateur", "tele"] {
        if let Some(f) = app.get_webview_window(n) { let _ = f.close(); }
    }
}
