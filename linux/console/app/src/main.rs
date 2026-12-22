//! grenOS Console — le mode jeu de grenOS, à la manette.
//!
//! Un paquet À PART (grenos-console), installé seulement quand la personne
//! le demande dans Paramètres, depuis les versions publiées sur GitHub. Rien
//! ne démarre tout seul : la Console s'ouvre quand on la lance, ou au
//! démarrage si la personne l'a choisi (Réglages → Démarrage).
//!
//! Les jeux : les MÊMES gestes que GrenLaunch. lance.rs et steam_compte.rs
//! sont ceux de linux/ui, inclus tels quels — un jeu se lance et s'installe
//! exactement pareil depuis le bureau et depuis la Console.
//!
//! Une seule Console à la fois : la relancer (menu, bouton Xbox, dock) ne fait
//! que montrer celle qui tourne, par une prise Unix dans $XDG_RUNTIME_DIR.

// lance.rs sert aussi à GrenLaunch : ce que la Console n'emploie pas (le
// paquet du lanceur Epic) ne compte pas comme une faute.
#[allow(dead_code)]
#[path = "../../../ui/src/lance.rs"]
mod lance;
#[path = "../../../ui/src/steam_compte.rs"]
mod steam_compte;

mod amis;
mod applis;
mod console;
mod manette;
mod navigateur;
mod pointeur;
mod systeme;

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

fn prise() -> PathBuf {
    let dossier = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(dossier).join("grenos-console.prise")
}

/// Une Console tourne déjà ? On lui demande de se montrer, et on s'arrête.
fn deja_ouverte() -> bool {
    match UnixStream::connect(prise()) {
        Ok(mut flux) => {
            let _ = flux.write_all(b"montrer\n");
            true
        }
        Err(_) => false,
    }
}

/// Faire revenir la Console (cachée pendant un jeu ou le bureau). Sous
/// Openbox, une fenêtre plein écran cachée puis remontrée peut rester
/// derrière ou hors écran : on la remet en plein écran et au premier plan,
/// et on le redemande un instant plus tard.
pub fn montrer(app: &tauri::AppHandle) {
    // La manette pilote de nouveau la Console, plus une souris.
    applis::MODE_SOURIS.store(false, std::sync::atomic::Ordering::SeqCst);
    pointeur::fermer_clavier(app);
    let Some(f) = app.get_webview_window("console") else {
        systeme::dire("montrer : pas de fenêtre");
        return;
    };
    systeme::dire("montrer");
    let _ = f.unminimize();
    let _ = f.show();
    let _ = f.set_always_on_top(true);
    let _ = f.set_fullscreen(true);
    let _ = f.set_focus();
    let app2 = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        let app3 = app2.clone();
        let _ = app2.run_on_main_thread(move || {
            if let Some(f) = app3.get_webview_window("console") {
                let _ = f.set_focus();
                // Au premier plan le temps de revenir, pas au-dessus de tout ensuite.
                let _ = f.set_always_on_top(false);
            }
        });
    });
}

/// Cacher la Console : le jeu ou le bureau est dessous, elle reste ouverte.
pub fn cacher(app: &tauri::AppHandle) {
    applis::MODE_SOURIS.store(false, std::sync::atomic::Ordering::SeqCst);
    if let Some(f) = app.get_webview_window("console") {
        let _ = f.hide();
    }
}

fn ecouter_prise(app: tauri::AppHandle) {
    let chemin = prise();
    let _ = std::fs::remove_file(&chemin);
    let Ok(ecoute) = UnixListener::bind(&chemin) else { return };
    std::thread::spawn(move || {
        for flux in ecoute.incoming().flatten() {
            let mut demande = String::new();
            let _ = (&flux).take(64).read_to_string(&mut demande);
            systeme::dire(&format!("prise : {}", demande.trim()));
            if demande.trim() == "montrer" {
                let app2 = app.clone();
                let _ = app.run_on_main_thread(move || montrer(&app2));
            }
        }
    });
}

fn main() {
    if deja_ouverte() {
        return;
    }
    tauri::Builder::default()
        .setup(|app| {
            let fenetre = WebviewWindowBuilder::new(app, "console", WebviewUrl::App("index.html".into()))
                .title("grenOS Console")
                .fullscreen(true)
                .decorations(false)
                // Transparente : en jeu, le volet du bouton Xbox laisse voir le
                // jeu à travers (picom compose). La page est opaque ailleurs.
                .transparent(true)
                .build()?;
            let _ = fenetre.set_focus();
            ecouter_prise(app.handle().clone());
            pointeur::demarrer(app.handle().clone());
            manette::ecouter(app.handle().clone());
            console::surveiller_jeu(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            lance::lance_vue,
            lance::lance_jouer,
            lance::lance_installer,
            lance::lance_steam_installer,
            lance::lance_ouvrir,
            console::console_etat,
            console::console_installer,
            console::console_desinstaller,
            console::console_reveil_manette,
            console::console_veille,
            console::console_quitter,
            console::console_bureau,
            console::console_cacher,
            console::console_demarrage,
            console::console_jeu_ouvert,
            console::console_suivre,
            console::console_fermer_jeu,
            console::installer,
            amis::console_amis,
            amis::console_cle_steam,
            amis::console_discord,
            amis::console_discord_serveur,
            navigateur::console_page_ouverte,
            navigateur::console_page_reprendre,
            navigateur::console_page_fermer,
            applis::console_navigateurs,
            applis::console_navigateur_choisir,
            applis::console_ouvrir_web,
            applis::console_applications,
            applis::console_application,
            applis::console_steam,
            applis::console_discord_ici,
            applis::console_discord_micro,
            pointeur::console_clavier_texte,
            pointeur::console_clavier_touche,
            pointeur::console_clavier_fermer,
            pointeur::console_souris_vitesse,
            console::console_eteindre,
            console::console_journal,
        ])
        .run(tauri::generate_context!())
        .expect("grenOS Console n'a pas pu démarrer");
    let _ = std::fs::remove_file(prise());
}
