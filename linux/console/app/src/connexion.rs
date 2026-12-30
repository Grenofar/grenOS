//! L'écran de connexion à la manette. LightDM le lance avant toute session
//! (sous le compte « lightdm », sans gestionnaire de fenêtres), par
//! /usr/lib/grenos-console/connexion : s'il échoue, celui de grenOS prend sa
//! place, on peut donc toujours se connecter.
//!
//! La page (connexion.html) dessine ; ici, on parle à LightDM par sa
//! bibliothèque, ouverte à la demande : la Console elle-même n'en a pas besoin.
//! Le mot de passe va de la page à LightDM, et nulle part ailleurs.

use crate::systeme::dire;
use gtk::glib;
use gtk::glib::translate::{FromGlibPtrNone, FromGlibPtrFull, ToGlibPtr};
use gtk::prelude::*;
use serde::Serialize;
use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

type Objet = *mut glib::gobject_ffi::GObject;

struct Lightdm { poignee: *mut c_void, accueil: glib::Object }

thread_local! { static DM: RefCell<Option<Lightdm>> = const { RefCell::new(None) }; }
static PRETE: AtomicBool = AtomicBool::new(false);
/// Le numéro de l'attente en cours : une réponse le change, et la garde de
/// l'attente d'avant ne fait plus rien.
static ATTENTE: AtomicU32 = AtomicU32::new(0);

#[derive(Serialize, Clone)]
pub struct Compte { nom: String, affiche: String, ouvert: bool }

#[derive(Serialize)]
pub struct Etat { comptes: Vec<Compte>, choisi: Option<String>, veille: bool, eteindre: bool }

/// Une fonction de la bibliothèque de LightDM.
fn fonction(poignee: *mut c_void, nom: &str) -> Result<*mut c_void, String> {
    let n = CString::new(nom).unwrap();
    // SAFETY : poignée rendue par dlopen, nom terminé par zéro.
    let f = unsafe { libc::dlsym(poignee, n.as_ptr()) };
    if f.is_null() { Err(format!("{nom} manque")) } else { Ok(f) }
}

macro_rules! appeler {
    ($p:expr, $nom:literal, fn($($t:ty),*) -> $r:ty, $($a:expr),*) => {
        // SAFETY : signatures de lightdm-gobject-1 (lightdm/greeter.h, user.h, power.h).
        fonction($p, $nom).map(|f| unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($t),*) -> $r>(f)($($a),*) })
    };
}

fn faute(e: *mut glib::ffi::GError) -> String {
    if e.is_null() { return "LightDM ne répond pas".into(); }
    // SAFETY : une erreur GLib rendue par la bibliothèque, à nous de la libérer.
    unsafe { glib::Error::from_glib_full(e) }.message().to_string()
}

fn relier(app: &tauri::AppHandle) -> Result<Lightdm, String> {
    // SAFETY : une bibliothèque du système, gardée ouverte jusqu'à la fin.
    let poignee = unsafe { libc::dlopen(c"liblightdm-gobject-1.so.0".as_ptr(), libc::RTLD_NOW) };
    if poignee.is_null() { return Err("liblightdm-gobject-1 absente".into()); }
    let brut = appeler!(poignee, "lightdm_greeter_new", fn() -> Objet,)?;
    // SAFETY : un objet neuf, dont nous prenons la référence.
    let accueil: glib::Object = unsafe { glib::Object::from_glib_full(brut) };
    let a = app.clone();
    // Première question : le mot de passe, que la page a déjà. Les suivantes
    // (mot de passe expiré, second facteur) : la page les pose.
    accueil.connect_local("show-prompt", false, move |v| {
        let texte = v.get(1).and_then(|t| t.get::<String>().ok()).unwrap_or_default();
        let mot = MOT.with(|m| m.borrow_mut().take());
        match mot {
            Some(m) => if let Err(e) = repondre(&m) { refuser(&a, &e); },
            None => {
                // La personne a tout son temps pour répondre.
                ATTENTE.fetch_add(1, Ordering::SeqCst);
                let _ = a.emit("connexion-question", texte.trim().trim_end_matches(':').to_string());
            }
        }
        None
    });
    let a = app.clone();
    accueil.connect_local("show-message", false, move |v| {
        let _ = a.emit("connexion-message", v.get(1).and_then(|t| t.get::<String>().ok()).unwrap_or_default());
        None
    });
    let a = app.clone();
    accueil.connect_local("authentication-complete", false, move |_| {
        // Après ce signal, pas dedans : ouvrir la session attend LightDM.
        let a = a.clone();
        glib::idle_add_local_once(move || finir(&a));
        None
    });
    let mut e = std::ptr::null_mut();
    let ok = appeler!(poignee, "lightdm_greeter_connect_to_daemon_sync", fn(Objet, *mut *mut glib::ffi::GError) -> c_int, accueil.to_glib_none().0, &mut e)?;
    if ok == 0 { return Err(faute(e)); }
    Ok(Lightdm { poignee, accueil })
}

thread_local! { static MOT: RefCell<Option<String>> = const { RefCell::new(None) }; }

fn repondre(mot: &str) -> Result<(), String> {
    let m = CString::new(mot).map_err(|_| "Ce mot de passe ne peut pas être lu.")?;
    DM.with(|d| {
        let d = d.borrow();
        let d = d.as_ref().ok_or("LightDM ne répond pas.")?;
        let mut e = std::ptr::null_mut();
        let ok = appeler!(d.poignee, "lightdm_greeter_respond", fn(Objet, *const c_char, *mut *mut glib::ffi::GError) -> c_int, d.accueil.to_glib_none().0, m.as_ptr(), &mut e)?;
        if ok == 1 { Ok(()) } else { Err(faute(e)) }
    })
}

/// La page montre le chargement et n'écoute plus rien : elle ne doit jamais y
/// rester. Sans réponse en 40 secondes, on arrête l'essai et on le lui dit.
fn attendre(app: &tauri::AppHandle) {
    let n = ATTENTE.fetch_add(1, Ordering::SeqCst) + 1;
    let a = app.clone();
    glib::timeout_add_local_once(Duration::from_secs(40), move || {
        if ATTENTE.load(Ordering::SeqCst) != n { return; }
        DM.with(|d| if let Some(d) = d.borrow().as_ref() { annuler(d); });
        refuser(&a, "La connexion ne répond pas. Réessaie.");
    });
}

fn annuler(d: &Lightdm) {
    let a = d.accueil.to_glib_none().0;
    if appeler!(d.poignee, "lightdm_greeter_get_in_authentication", fn(Objet) -> c_int, a) == Ok(1) {
        let _ = appeler!(d.poignee, "lightdm_greeter_cancel_authentication", fn(Objet, *mut *mut glib::ffi::GError) -> c_int, a, std::ptr::null_mut());
    }
}

/// La page redemande. `raison` vide : le mot de passe n'est pas le bon.
fn refuser(app: &tauri::AppHandle, raison: &str) {
    ATTENTE.fetch_add(1, Ordering::SeqCst);
    MOT.with(|m| m.borrow_mut().take());
    if !raison.is_empty() { dire(&format!("connexion : {raison}")); }
    let _ = app.emit("connexion-refusee", raison);
}

/// LightDM a jugé : la session s'ouvre, ou la page redemande.
fn finir(app: &tauri::AppHandle) {
    // Un compte sans mot de passe n'a rien demandé : ne pas garder le nôtre.
    MOT.with(|m| m.borrow_mut().take());
    let bon = DM.with(|d| d.borrow().as_ref().is_some_and(|d|
        appeler!(d.poignee, "lightdm_greeter_get_is_authenticated", fn(Objet) -> c_int, d.accueil.to_glib_none().0) == Ok(1)));
    if !bon { return refuser(app, ""); }
    let _ = app.emit("connexion-ouverte", ());
    // LightDM doit nous arrêter tout de suite. Sinon, l'écran de connexion de
    // grenOS prend la place. Un fil à part : l'appel ci-dessous peut bloquer.
    let n = ATTENTE.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(20));
        if ATTENTE.load(Ordering::SeqCst) != n { return; }
        dire("connexion : LightDM n'ouvre pas la session, l'écran de grenOS prend la place");
        std::process::exit(3);
    });
    // Le temps que le chargement soit vraiment à l'écran : l'appel fige notre
    // fenêtre, et LightDM nous arrête aussitôt après.
    let a = app.clone();
    glib::timeout_add_local_once(Duration::from_millis(100), move || {
        if let Err(e) = ouvrir_la_session() {
            dire(&format!("connexion : {e}"));
            refuser(&a, "La session ne s'est pas ouverte. Réessaie.");
        }
    });
}

fn ouvrir_la_session() -> Result<(), String> {
    DM.with(|d| {
        let d = d.borrow();
        let d = d.as_ref().ok_or("LightDM ne répond pas")?;
        let mut e = std::ptr::null_mut();
        // Session vide : celle du compte, « grenos » par défaut.
        let ok = appeler!(d.poignee, "lightdm_greeter_start_session_sync", fn(Objet, *const c_char, *mut *mut glib::ffi::GError) -> c_int, d.accueil.to_glib_none().0, std::ptr::null(), &mut e)?;
        if ok == 1 { Ok(()) } else { Err(faute(e)) }
    })
}

fn comptes(d: &Lightdm) -> Vec<Compte> {
    let Ok(liste) = appeler!(d.poignee, "lightdm_user_list_get_instance", fn() -> Objet,) else { return vec![] };
    let Ok(mut g) = appeler!(d.poignee, "lightdm_user_list_get_users", fn(Objet) -> *mut glib::ffi::GList, liste) else { return vec![] };
    let mut r = vec![];
    while !g.is_null() {
        // SAFETY : une liste d'utilisateurs qui appartient à la bibliothèque : on lit.
        let u: glib::Object = unsafe { let u = glib::Object::from_glib_none((*g).data as Objet); g = (*g).next; u };
        let t = |p: &str| u.property::<Option<String>>(p).unwrap_or_default();
        let nom = t("name");
        if nom.is_empty() { continue; }
        let affiche = Some(t("display-name")).filter(|a| !a.is_empty()).unwrap_or_else(|| nom.clone());
        r.push(Compte { nom, affiche, ouvert: u.property::<bool>("logged-in") });
    }
    r
}

/// Le dernier compte entré : proposé le premier la fois suivante.
fn dernier() -> std::path::PathBuf { crate::systeme::maison().join("grenos-console-dernier") }

#[tauri::command]
fn connexion_etat() -> Etat {
    DM.with(|d| {
        let d = d.borrow();
        let Some(d) = d.as_ref() else { return Etat { comptes: vec![], choisi: None, veille: false, eteindre: false } };
        let propose = appeler!(d.poignee, "lightdm_greeter_get_select_user_hint", fn(Objet) -> *const c_char, d.accueil.to_glib_none().0)
            // SAFETY : un texte de la bibliothèque, copié aussitôt.
            .ok().filter(|p| !p.is_null()).map(|p| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned());
        let choisi = propose.or_else(|| std::fs::read_to_string(dernier()).ok().map(|t| t.trim().to_string()));
        let peut = |n: &str| match n {
            "veille" => appeler!(d.poignee, "lightdm_get_can_suspend", fn() -> c_int,) == Ok(1),
            _ => appeler!(d.poignee, "lightdm_get_can_shutdown", fn() -> c_int,) == Ok(1),
        };
        let comptes = comptes(d);
        if comptes.is_empty() {
            // Personne à choisir : celui de grenOS sait demander un nom.
            dire("connexion : aucun compte trouvé, l'écran de grenOS prend la place");
            std::process::exit(3);
        }
        Etat { comptes, choisi, veille: peut("veille"), eteindre: peut("eteindre") }
    })
}

/// La page est dessinée, on peut s'en servir.
#[tauri::command]
fn connexion_prete() { PRETE.store(true, Ordering::SeqCst); }

/// Essayer ce compte avec ce mot de passe.
#[tauri::command]
fn connexion_essayer(app: tauri::AppHandle, compte: String, mot: String) -> Result<(), String> {
    let c = CString::new(compte.clone()).map_err(|_| "compte refusé")?;
    let _ = std::fs::write(dernier(), &compte);
    DM.with(|d| {
        let d = d.borrow();
        let d = d.as_ref().ok_or("LightDM ne répond pas.")?;
        annuler(d);
        let mut e = std::ptr::null_mut();
        let ok = appeler!(d.poignee, "lightdm_greeter_authenticate", fn(Objet, *const c_char, *mut *mut glib::ffi::GError) -> c_int, d.accueil.to_glib_none().0, c.as_ptr(), &mut e)?;
        if ok == 1 { Ok(()) } else { Err(faute(e)) }
    })?;
    // La question de LightDM arrive plus tard, par la boucle de GTK.
    MOT.with(|m| *m.borrow_mut() = Some(mot));
    attendre(&app);
    Ok(())
}

/// La réponse à une question de plus (mot de passe à changer…).
#[tauri::command]
fn connexion_repondre(app: tauri::AppHandle, mot: String) -> Result<(), String> {
    repondre(&mot)?;
    attendre(&app);
    Ok(())
}

#[tauri::command]
fn connexion_alimentation(geste: String) -> Result<(), String> {
    DM.with(|d| {
        let d = d.borrow();
        let p = d.as_ref().ok_or("LightDM ne répond pas.")?.poignee;
        let e = std::ptr::null_mut();
        let ok = match geste.as_str() {
            "eteindre" => appeler!(p, "lightdm_shutdown", fn(*mut *mut glib::ffi::GError) -> c_int, e),
            "veille" => appeler!(p, "lightdm_suspend", fn(*mut *mut glib::ffi::GError) -> c_int, e),
            _ => return Err("geste inconnu".into()),
        }?;
        if ok == 1 { Ok(()) } else { Err("Refusé.".into()) }
    })
}

/// Pas de gestionnaire de fenêtres ici : la taille de l'écran, et le focus du
/// clavier, c'est à nous de les prendre.
fn occuper_l_ecran(f: &tauri::WebviewWindow) {
    let (Ok(g), Some(d)) = (f.gtk_window(), gtk::gdk::Display::default()) else { return };
    let Some(z) = d.primary_monitor().or_else(|| d.monitor(0)).map(|m| m.geometry()) else { return };
    g.resize(z.width(), z.height());
    g.move_(z.x(), z.y());
    g.show_all();
    if let Some(x) = g.window() {
        x.move_resize(z.x(), z.y(), z.width(), z.height());
        x.focus(0);
    }
}

pub fn ouvrir() {
    // Un dessin sans carte graphique : le compte « lightdm » n'y a pas toujours
    // droit, et un écran de connexion noir enfermerait dehors.
    // SAFETY : avant tout autre fil.
    unsafe {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
        std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
    }
    crate::manette::CONNEXION.store(true, Ordering::SeqCst);
    let r = tauri::Builder::default()
        .setup(|app| {
            let h = app.handle().clone();
            // Dès maintenant : avant la page, et après nous (LightDM nous arrête
            // sans prévenir), l'écran nu est de la couleur du chargement.
            crate::chargement::peindre_la_racine();
            let dm = relier(&h).map_err(|e| { dire(&format!("connexion : {e}")); e })?;
            DM.with(|d| *d.borrow_mut() = Some(dm));
            let f = WebviewWindowBuilder::new(app, "console", WebviewUrl::App("connexion.html".into()))
                .title("grenOS — connexion").decorations(false).incognito(true)
                .background_color(tauri::window::Color(5, 6, 10, 255)).build()?;
            occuper_l_ecran(&f);
            // La page tombe : plus rien à l'écran, et personne pour redemander.
            f.with_webview(|w| {
                w.inner().connect_local("web-process-terminated", false, |_| {
                    dire("connexion : la page est tombée, celle de grenOS prend la place");
                    std::process::exit(3);
                });
            })?;
            // Une télé allumée après le PC : la page reprend la taille de l'écran.
            if let Some(e) = gtk::gdk::Screen::default() {
                let f = f.clone();
                e.connect_monitors_changed(move |_| occuper_l_ecran(&f));
            }
            crate::manette::ecouter(h.clone());
            std::thread::spawn(move || {
                // Le focus une seconde fois, une fois la fenêtre vraiment là.
                std::thread::sleep(Duration::from_millis(700));
                let h2 = h.clone();
                let _ = h.run_on_main_thread(move || if let Some(f) = h2.get_webview_window("console") { occuper_l_ecran(&f) });
                std::thread::sleep(Duration::from_secs(14));
                if !PRETE.load(Ordering::SeqCst) {
                    dire("connexion : la page ne s'est pas dessinée, celle de grenOS prend la place");
                    std::process::exit(3);
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![crate::manette::console_manettes, crate::manette::console_vibrer, connexion_etat, connexion_prete, connexion_essayer, connexion_repondre, connexion_alimentation])
        .run(tauri::generate_context!());
    if let Err(e) = r { dire(&format!("connexion : {e}")); }
    // Arrivé ici, ce n'est pas LightDM qui nous a arrêtés.
    std::process::exit(3);
}
