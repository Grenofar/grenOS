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
// Les mises à jour de grenOS : la Console n'en emploie que l'état et le
// redémarrage, la préparation passe par mises_a_jour.rs.
#[allow(dead_code)]
#[path = "../../../ui/src/maj.rs"]
mod maj;
// Les réglages du PC : ceux de Paramètres, inclus tels quels (parametres.rs).
#[allow(dead_code)]
#[path = "../../../ui/src/connexions.rs"]
mod connexions;
#[allow(dead_code)]
#[path = "../../../ui/src/desinstaller.rs"]
mod desinstaller;
#[allow(dead_code)]
#[path = "../../../outils/src/commun.rs"]
mod commun;
#[allow(dead_code)]
#[path = "../../../outils/src/ecran.rs"]
mod ecran;
#[allow(dead_code)]
#[path = "../../../outils/src/materiel.rs"]
mod materiel;
#[allow(dead_code)]
#[path = "../../../outils/src/reglages.rs"]
mod reglages;

mod amis;
mod applis;
mod chargement;
mod connexion;
mod discord;
mod console;
mod emprunts;
mod fenetres;
mod manette;
mod mises_a_jour;
mod navigateur;
mod parametres;
mod pointeur;
mod suivi;
mod reveil;
mod systeme;
use emprunts::{fichiers, installer, premier, taches};

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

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

/// Comment la Console est à l'écran : cachée, en grand, ou en volet
/// par-dessus le jeu.
pub const CACHEE: u8 = 0;
pub const PLEINE: u8 = 1;
pub const VOLET: u8 = 2;
static FORME: AtomicU8 = AtomicU8::new(PLEINE);
/// Le bouton Xbox a demandé le volet, et la page le dessine.
static VOLET_DEMANDE: AtomicBool = AtomicBool::new(false);

pub fn forme() -> u8 { FORME.load(Ordering::SeqCst) }

/// Faire revenir la Console (cachée pendant un jeu ou le bureau), en grand.
/// Sous Openbox, une fenêtre plein écran cachée puis remontrée peut rester
/// derrière ou hors écran : on la remet en plein écran et au premier plan,
/// et on le redemande un instant plus tard.
pub fn montrer(app: &tauri::AppHandle) {
    // La manette pilote de nouveau la Console, plus une souris.
    applis::MODE_SOURIS.store(false, Ordering::SeqCst);
    pointeur::fermer_clavier(app);
    let Some(f) = app.get_webview_window("console") else {
        systeme::dire("montrer : pas de fenêtre");
        return;
    };
    VOLET_DEMANDE.store(false, Ordering::SeqCst);
    let avant = FORME.swap(PLEINE, Ordering::SeqCst);
    systeme::dire("montrer");
    suivi::console_revenue();
    if avant == VOLET { hors_gestionnaire(&f, false); }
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
            if forme() != PLEINE { return; }
            if let Some(f) = app3.get_webview_window("console") {
                let _ = f.set_focus();
                // Au premier plan le temps de revenir, pas au-dessus de tout
                // ensuite — sauf pendant un chargement (suivi.rs).
                if !suivi::en_attente() { let _ = f.set_always_on_top(false); }
            }
        });
    });
}

/// La même chose, depuis n'importe quel fil.
pub fn montrer_bientot(app: &tauri::AppHandle) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || montrer(&app2));
}

/// Le volet va s'ouvrir : la page le dessine d'abord (fenêtre encore cachée),
/// puis le demande avec la place de ses panneaux. Sans réponse d'elle, on
/// montre la fenêtre quand même.
pub fn annoncer_volet(app: &tauri::AppHandle) {
    VOLET_DEMANDE.store(true, Ordering::SeqCst);
    let _ = app.emit("console-revenue", true);
    let app2 = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        if !VOLET_DEMANDE.load(Ordering::SeqCst) { return; }
        systeme::dire("volet : la page tarde");
        let app3 = app2.clone();
        let _ = app2.run_on_main_thread(move || montrer_volet(&app3, &[]));
    });
}

/// Le volet du bouton Xbox, PAR-DESSUS le jeu et sans lui prendre le focus :
/// beaucoup de jeux en plein écran se réduisent dès qu'ils le perdent
/// (Rocket League, War Robots), et on ne voyait plus que le vide. Une fenêtre
/// hors du gestionnaire (« override-redirect ») passe au-dessus d'un plein
/// écran, et le jeu ne sait pas qu'elle est là. La manette, elle, est
/// réservée au volet tant qu'il est ouvert (manette::tenir).
pub fn montrer_volet(app: &tauri::AppHandle, panneaux: &[(i32, i32, i32, i32)]) {
    applis::MODE_SOURIS.store(false, Ordering::SeqCst);
    pointeur::fermer_clavier(app);
    let Some(f) = app.get_webview_window("console") else { return };
    VOLET_DEMANDE.store(false, Ordering::SeqCst);
    if FORME.swap(VOLET, Ordering::SeqCst) == VOLET { return; }
    manette::tenir(true);
    systeme::dire("volet");
    hors_gestionnaire(&f, true);
    decouper(&f, panneaux);
}

/// Sortir la fenêtre du gestionnaire de fenêtres (et la montrer), ou l'y
/// rendre (elle reste cachée : `montrer` la remet en plein écran).
fn hors_gestionnaire(f: &tauri::WebviewWindow, oui: bool) {
    use gtk::prelude::*;
    let Ok(g) = f.gtk_window() else { return };
    g.hide();
    let Some(x) = g.window() else { return };
    x.set_override_redirect(oui);
    g.set_accept_focus(!oui);
    x.shape_combine_region(None, 0, 0);
    if !oui { return; }
    let zone = suivi::ecran_du_jeu().and_then(|(px, py)| {
        let d = gtk::gdk::Display::default()?;
        d.monitor_at_point(px, py)
    }).or_else(|| gtk::gdk::Display::default().and_then(|d| d.monitor_at_window(&x))).map(|m| m.geometry());
    if let Some(z) = zone {
        g.resize(z.width(), z.height());
        g.move_(z.x(), z.y());
        x.move_resize(z.x(), z.y(), z.width(), z.height());
    }
    g.show();
    if let Some(z) = zone { x.move_resize(z.x(), z.y(), z.width(), z.height()); }
    x.raise();
}

/// La fenêtre du volet prend la forme de ses panneaux : entre eux, il n'y a pas
/// de fenêtre du tout, donc on voit le jeu à coup sûr — sans compter sur la
/// transparence, qui dépend du compositeur et de la carte graphique.
fn decouper(f: &tauri::WebviewWindow, panneaux: &[(i32, i32, i32, i32)]) {
    use gtk::prelude::*;
    let Some(x) = f.gtk_window().ok().and_then(|g| g.window()) else { return };
    if panneaux.is_empty() { return; }
    let r = gtk::cairo::Region::create();
    for (a, b, l, h) in panneaux { let _ = r.union_rectangle(&gtk::cairo::RectangleInt::new(*a, *b, *l, *h)); }
    x.shape_combine_region(Some(&r), 0, 0);
}

/// La page a dessiné le volet (ou un message de plus par-dessus).
#[tauri::command]
fn console_volet_forme(app: tauri::AppHandle, panneaux: Vec<(i32, i32, i32, i32)>) {
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || match forme() {
        CACHEE if VOLET_DEMANDE.load(Ordering::SeqCst) => montrer_volet(&app2, &panneaux),
        VOLET => if let Some(f) = app2.get_webview_window("console") { decouper(&f, &panneaux) },
        _ => {}
    });
}

/// La page quitte le volet pour la Console entière.
#[tauri::command]
fn console_montrer(app: tauri::AppHandle) { montrer_bientot(&app); }

/// Cacher la Console : le jeu ou le bureau est dessous, elle reste ouverte.
pub fn cacher(app: &tauri::AppHandle) {
    applis::MODE_SOURIS.store(false, Ordering::SeqCst);
    VOLET_DEMANDE.store(false, Ordering::SeqCst);
    let avant = FORME.swap(CACHEE, Ordering::SeqCst);
    // Le jeu retrouve la manette tout de suite, dès les boutons relâchés.
    manette::tenir(false);
    let app2 = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(f) = app2.get_webview_window("console") {
            if avant == VOLET { hors_gestionnaire(&f, false); } else { let _ = f.hide(); }
        }
    });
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

fn attendre_gestionnaire() {
    let Some(e) = fenetres::Ecran::ouvrir() else { return };
    for _ in 0..200 {
        if e.gestionnaire() { return; }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    systeme::dire("pas de gestionnaire de fenêtres après dix secondes");
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        // L'écran de connexion à la manette (LightDM le lance, avant toute session).
        Some("--connexion") => return connexion::ouvrir(),
        // Le chargement, entre la connexion et la Console.
        Some("--chargement") => return chargement::ouvrir(),
        _ => {}
    }
    if deja_ouverte() {
        return;
    }
    // En session Console, on arrive avant le gestionnaire de fenêtres : sans
    // lui, pas de plein écran.
    if suivi::en_session() { attendre_gestionnaire(); }
    tauri::Builder::default()
        .manage(maj::Etat::default())
        .setup(|app| {
            let fenetre = WebviewWindowBuilder::new(app, "console", WebviewUrl::App("index.html".into()))
                .title("grenOS Console")
                .fullscreen(true)
                .decorations(false)
                // Transparente : en jeu, le volet du bouton Xbox laisse voir le
                // jeu à travers (picom compose). La page est opaque ailleurs.
                .transparent(true)
                .build()?;
            fenetre.on_window_event(|e| if let tauri::WindowEvent::Focused(oui) = e { manette::FOCUS.store(*oui, Ordering::SeqCst); });
            let _ = fenetre.set_focus();
            ecouter_prise(app.handle().clone());
            pointeur::demarrer(app.handle().clone());
            manette::ecouter(app.handle().clone());
            console::surveiller_jeu(app.handle().clone());
            suivi::surveiller(app.handle().clone());
            console::garde_de_la_page();
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            lance::lance_vue,
            lance::lance_jouer,
            lance::lance_installer,
            lance::lance_steam_installer,
            lance::lance_ouvrir,
            console::console_etat,
            mises_a_jour::console_maj_etat,
            mises_a_jour::console_maj_tout,
            maj::maj_redemarrer,
            connexions::connexions_etat,
            connexions::connexions_wifi_liste,
            connexions::connexions_wifi_enregistres,
            connexions::connexions_wifi_radio,
            connexions::connexions_wifi_connecter,
            connexions::connexions_wifi_deconnecter,
            connexions::connexions_wifi_oublier,
            connexions::connexions_bt_liste,
            connexions::connexions_bt_radio,
            connexions::connexions_bt_chercher,
            connexions::connexions_bt_lier,
            connexions::connexions_bt_delier,
            connexions::connexions_bt_oublier,
            connexions::connexions_bt_sortie,
            connexions::connexions_bt_micro,
            connexions::connexions_bt_adaptateur,
            connexions::connexions_bt_reparer,
            desinstaller::reglages_applications,
            desinstaller::reglages_desinstaller_apercu,
            desinstaller::reglages_desinstaller,
            parametres::console_son,
            parametres::console_son_regler,
            parametres::console_ecrans,
            parametres::console_ecran_essayer,
            parametres::console_ecran_garder,
            parametres::console_reglage_ouvrir,
            console::console_desinstaller,
            console::console_reveil_manette,
            reveil::console_reveil_pret,
            console::console_veille,
            console::console_quitter,
            console::console_bureau,
            console::console_cacher,
            console::console_demarrage,
            console::console_jeu_ouvert,
            console::console_suivre,
            console::console_oublier,
            console::console_fermer_jeu,
            console::installer,
            amis::console_amis,
            amis::console_ami_ecrire,
            amis::console_ami_chercher,
            amis::console_ami_ajouter,
            amis::console_discord,
            amis::console_discord_serveur,
            discord::console_discord_relier,
            discord::console_discord_compte,
            discord::console_discord_delier,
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
            pointeur::console_souris_taille,
            manette::console_manettes,
            manette::console_vibrer,
            suivi::console_steam_pret,
            suivi::console_annuler,
            console::console_eteindre,
            console::console_journal,
            console::console_prete,
            console_montrer,
            console_volet_forme,
            suivi::console_arriere,
            suivi::console_arriere_voir,
            suivi::console_arriere_fermer,
            suivi::console_lanceur,
            suivi::console_attente_voir,
        ])
        .run(tauri::generate_context!())
        .expect("grenOS Console n'a pas pu démarrer");
    let _ = std::fs::remove_file(prise());
}
