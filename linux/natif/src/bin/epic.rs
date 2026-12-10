//! /usr/bin/grenos-epic-connexion : se connecter à Epic Games (Heroic) dans
//! le navigateur principal (24 novembre, en Rust le 9 décembre). La logique
//! est dans linux/outils (src/epic.rs) ; ici, les deux fenêtres et le guet.
//!
//! ```text
//! grenos-epic-connexion            la fenêtre, et la page dans le navigateur
//! grenos-epic-connexion --guetter  attendre la fenêtre de connexion de
//!                                  Heroic et proposer le navigateur à la
//!                                  place (lancé par grenos-session)
//! grenos-epic-connexion --proposer XID   la question, pour cette fenêtre
//! ```

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gdk, glib};
use outils::epic;

#[derive(Default)]
struct Vu {
    code: String,
    fini: bool,
    onglet: String,
    essais: HashMap<String, u32>,
    en_cours: bool,
}

fn fenetre() {
    let f = gtk::Window::new(gtk::WindowType::Toplevel);
    f.set_title("Connexion à Epic Games");
    f.set_icon_name(Some(epic::HEROIC));
    f.set_keep_above(true);
    f.set_position(gtk::WindowPosition::Center);
    f.connect_destroy(|_| gtk::main_quit());

    let boite = gtk::Box::new(gtk::Orientation::Vertical, 12);
    boite.set_margin_top(18);
    boite.set_margin_bottom(18);
    boite.set_margin_start(18);
    boite.set_margin_end(18);
    f.add(&boite);

    let titre = gtk::Label::new(None);
    titre.set_xalign(0.0);
    titre.set_markup("<b><big>Se connecter avec ton navigateur</big></b>");
    boite.pack_start(&titre, false, false, 0);
    let etapes = gtk::Label::new(None);
    etapes.set_xalign(0.0);
    etapes.set_line_wrap(true);
    etapes.set_max_width_chars(60);
    etapes.set_markup(
        "1. La page d'Epic Games s'est ouverte dans ton <b>navigateur principal</b> : \
         connecte-toi (« Se connecter avec Google » y propose tes comptes enregistrés).\n\
         2. C'est tout : quand Epic affiche sa page de texte (<tt>authorizationCode</tt>), \
         grenOS la lit lui-même, ferme l'onglet et connecte Heroic.\n\
         Si rien ne se passe : sur cette page, <b>Ctrl+A</b> puis <b>Ctrl+C</b>.",
    );
    boite.pack_start(&etapes, false, false, 0);
    let champ = gtk::Entry::new();
    champ.set_placeholder_text(Some("…ou colle ici le texte de la page (Ctrl+V)"));
    boite.pack_start(&champ, false, false, 0);
    let etat = gtk::Label::new(Some("En attente du code dans le presse-papier…"));
    etat.set_xalign(0.0);
    etat.set_line_wrap(true);
    etat.set_max_width_chars(60);
    etat.style_context().add_class("dim-label");
    boite.pack_start(&etat, false, false, 0);

    let vu = Rc::new(RefCell::new(Vu::default()));
    let rangee = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let rouvrir = gtk::Button::with_label("Rouvrir la page");
    {
        let vu = vu.clone();
        rouvrir.connect_clicked(move |_| {
            vu.borrow_mut().essais.clear(); // le nouvel onglet sera relu
            outils::navigateur::ouvrir(&[epic::page()]);
        });
    }
    let fermer = gtk::Button::with_label("Fermer");
    {
        let f = f.clone();
        fermer.connect_clicked(move |_| f.close());
    }
    rangee.pack_start(&rouvrir, false, false, 0);
    rangee.pack_end(&fermer, false, false, 0);
    boite.pack_start(&rangee, false, false, 0);

    let presse = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
    let essayer: Rc<dyn Fn(String)> = {
        let (vu, etat, f, presse) = (vu.clone(), etat.clone(), f.clone(), presse.clone());
        Rc::new(move |texte: String| {
            let code = epic::code_de(&texte);
            {
                let v = vu.borrow();
                if code.is_empty() || code == v.code || v.fini {
                    return;
                }
            }
            {
                let mut v = vu.borrow_mut();
                v.code = code.clone();
                v.en_cours = true;
            }
            etat.set_text("Code reçu, connexion de Heroic à Epic…");
            epic::dire("code d'autorisation recu, connexion");
            let (envoi, reception) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = envoi.send(epic::connecter(&code));
            });
            let (vu, etat, f, presse) = (vu.clone(), etat.clone(), f.clone(), presse.clone());
            glib::timeout_add_local(Duration::from_millis(200), move || {
                let Ok((souci, nom)) = reception.try_recv() else { return glib::ControlFlow::Continue };
                vu.borrow_mut().en_cours = false;
                if !souci.is_empty() {
                    etat.set_text(&souci);
                    epic::dire(&format!("refus : {souci}"));
                    return glib::ControlFlow::Break;
                }
                vu.borrow_mut().fini = true;
                let onglet = vu.borrow().onglet.clone();
                if !onglet.is_empty() {
                    epic::fermer_onglet(&onglet);
                }
                // Le code n'a plus de valeur, mais on ne le laisse pas traîner.
                presse.set_text("");
                epic::dire(&format!("connecte{}", if nom.is_empty() { String::new() } else { format!(" ({nom})") }));
                let compte = if nom.is_empty() { String::new() } else { format!("Compte {nom}. ") };
                epic::prevenir("Epic Games connecté", &format!("{compte}Heroic redémarre avec ton compte."));
                epic::relancer_heroic();
                f.close();
                glib::ControlFlow::Break
            });
        })
    };

    {
        let (vu, essayer, presse) = (vu.clone(), essayer.clone(), presse.clone());
        glib::timeout_add_local(Duration::from_millis(800), move || {
            if vu.borrow().fini {
                return glib::ControlFlow::Break;
            }
            let essayer = essayer.clone();
            presse.request_text(move |_, t| essayer(t.map(|t| t.to_string()).unwrap_or_default()));
            glib::ControlFlow::Continue
        });
    }
    {
        // La page du code est-elle ouverte ? Alors on la copie nous-mêmes —
        // trois fois au plus par fenêtre (une page encore en chargement).
        let (vu, etat, f) = (vu.clone(), etat.clone(), f.clone());
        glib::timeout_add_local(Duration::from_millis(1500), move || {
            if vu.borrow().fini {
                return glib::ControlFlow::Break;
            }
            if vu.borrow().en_cours {
                return glib::ControlFlow::Continue;
            }
            for xid in epic::onglets_du_code() {
                let mut v = vu.borrow_mut();
                let n = v.essais.entry(xid.clone()).or_insert(0);
                if *n >= 3 {
                    continue;
                }
                *n += 1;
                v.onglet = xid.clone();
                drop(v);
                etat.set_text("Page d'Epic trouvée, lecture du code…");
                epic::dire("page du code vue dans le navigateur, copie automatique");
                epic::copier_onglet(&xid);
                f.present();
                break;
            }
            glib::ControlFlow::Continue
        });
    }
    champ.connect_changed(move |c| essayer(c.text().to_string()));
    f.show_all();
    f.present();
    gtk::main();
}

/// Quand Heroic ouvre une fenêtre de connexion, proposer le navigateur.
fn guetter() -> ! {
    let soi = std::env::current_exe().unwrap_or_else(|_| "/usr/bin/grenos-epic-connexion".into());
    let mut deja: HashSet<String> = HashSet::new();
    loop {
        std::thread::sleep(Duration::from_secs(2));
        let vues = epic::fenetres_heroic();
        for (xid, titre) in &vues {
            if deja.contains(xid) || !epic::titre_de_connexion(titre) {
                continue;
            }
            deja.insert(xid.clone());
            epic::dire(&format!("fenetre de connexion de Heroic vue ({titre}), navigateur propose"));
            let _ = std::process::Command::new("setsid").arg(&soi).args(["--proposer", xid]).spawn();
        }
        deja.retain(|x| vues.iter().any(|(v, _)| v == x));
    }
}

/// La question, à côté de la fenêtre de Heroic : navigateur, ou rester.
fn proposer(xid: &str) -> i32 {
    if gtk::init().is_err() {
        return 1;
    }
    let d = gtk::MessageDialog::new(None::<&gtk::Window>, gtk::DialogFlags::empty(), gtk::MessageType::Question,
                                    gtk::ButtonsType::None, "Se connecter dans ton navigateur ?");
    d.set_title("Connexion à Epic Games");
    d.set_keep_above(true);
    d.set_secondary_text(Some("Ton navigateur principal a déjà tes comptes (Google…) enregistrés. grenOS donnera ensuite la connexion à Heroic."));
    d.add_button("Rester ici", gtk::ResponseType::Cancel);
    d.add_button("Utiliser mon navigateur", gtk::ResponseType::Ok);
    d.set_default_response(gtk::ResponseType::Ok);
    let reponse = d.run();
    d.close();
    while gtk::events_pending() {
        gtk::main_iteration();
    }
    if reponse != gtk::ResponseType::Ok {
        epic::dire("navigateur refuse, connexion dans Heroic");
        return 0;
    }
    epic::fermer_fenetre(xid);
    connexion()
}

fn connexion() -> i32 {
    if !epic::heroic_installe() {
        epic::prevenir("Heroic n'est pas installé", "Installe-le depuis GrenLaunch › Plateformes.");
        return 1;
    }
    if gtk::init().is_err() {
        return 1;
    }
    outils::navigateur::ouvrir(&[epic::page()]);
    epic::dire("page de connexion ouverte dans le navigateur principal");
    fenetre();
    0
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let code = match a.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["--proposer", xid, ..] if xid.chars().all(|c| c.is_ascii_digit()) => proposer(xid),
        l if l.contains(&"--guetter") => guetter(),
        _ => connexion(),
    };
    std::process::exit(code);
}
