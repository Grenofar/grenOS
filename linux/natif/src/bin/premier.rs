//! /usr/bin/grenos-premier — le SECOURS du premier démarrage, en GTK natif
//! (9 décembre ; avant, l'assistant Python).
//!
//! L'assistant qu'on montre est grenos-ui (page « premier »). Mais c'est le
//! SEUL programme dont une panne empêche d'entrer dans la machine, et un
//! moteur web a des façons de tomber qu'un programme GTK n'a pas (une carte
//! graphique qui laisse une fenêtre blanche). grenos-premier-lanceur lance
//! ce secours quand grenos-ui ne s'affiche pas, ou se termine sans avoir
//! nommé la machine.
//!
//! Il ne demande que l'indispensable : le nom, et le clavier (sans lui, on ne
//! peut plus taper son propre mot de passe). Le reste — thème, mot de passe,
//! mises à jour — se règle ensuite dans les Réglages. Le compte est créé par
//! le MÊME code que grenos-ui (linux/outils, src/premier.rs).

use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib};
use outils::premier;

/// Une ligne sur le port série : c'est par là que la CI nous regarde.
fn dire(texte: &str) {
    if let Ok(mut port) = std::fs::OpenOptions::new().write(true).open("/dev/ttyS0") {
        use std::io::Write;
        let _ = writeln!(port, "grenos: {texte}");
    }
    eprintln!("grenos-premier: {texte}");
}

const STYLE: &str = "
window { background: #0b1020; color: #e8ecf7; }
.titre { font-size: 26px; font-weight: bold; }
.note { color: #9aa4bf; }
.souci { color: #ff8a8a; }
entry, combobox button { min-height: 38px; font-size: 15px; }
button.principal { background: #7c5cff; color: white; min-height: 40px; padding: 0 26px; border: none; }
";

fn main() {
    dire("premier ecran : le secours demarre");
    // SAFETY: geteuid ne fait que lire.
    if unsafe { libc::geteuid() } != 0 {
        eprintln!("grenos-premier doit être lancé par le système, en root.");
        std::process::exit(1);
    }
    if std::path::Path::new(premier::IDENTITE).exists() {
        return;
    }
    // live-config crée le compte de la session pendant le démarrage, et rien
    // ne garantit qu'il soit déjà là. Renommer un compte inexistant donnerait
    // une machine où personne ne peut entrer : on l'attend, une minute au plus.
    for _ in 0..60 {
        if !premier::compte_actuel().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    if gtk::init().is_err() {
        dire("premier : secours sans ecran");
        std::process::exit(1);
    }
    let style = gtk::CssProvider::new();
    let _ = style.load_from_data(STYLE.as_bytes());
    if let Some(ecran) = gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(&ecran, &style, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    }

    let donnees = premier::donnees();
    let f = gtk::Window::new(gtk::WindowType::Toplevel);
    f.set_title("Bienvenue dans grenOS");
    f.set_default_size(620, 420);
    f.set_position(gtk::WindowPosition::Center);
    f.connect_delete_event(|_, _| glib::Propagation::Stop); // pas de nom, pas de sortie
    let boite = gtk::Box::new(gtk::Orientation::Vertical, 14);
    for m in [48] {
        boite.set_margin_top(m);
        boite.set_margin_bottom(m);
        boite.set_margin_start(m);
        boite.set_margin_end(m);
    }
    f.add(&boite);
    let etiquette = |texte: &str, classe: &str| {
        let l = gtk::Label::new(Some(texte));
        l.set_xalign(0.0);
        l.set_line_wrap(true);
        if !classe.is_empty() {
            l.style_context().add_class(classe);
        }
        l
    };
    boite.pack_start(&etiquette("Bienvenue dans grenOS", "titre"), false, false, 0);
    boite.pack_start(&etiquette("Ton nom, et ton clavier : c'est tout ce qu'il faut pour entrer. Le reste se règle ensuite dans les Réglages.", "note"), false, false, 0);
    let nom = gtk::Entry::new();
    nom.set_placeholder_text(Some("Ton nom"));
    boite.pack_start(&nom, false, false, 0);
    let adresse = etiquette("ton-nom@grenos", "note");
    boite.pack_start(&adresse, false, false, 0);
    let clavier = gtk::ComboBoxText::new();
    for c in &donnees.claviers {
        clavier.append_text(&c.nom);
    }
    clavier.set_active(Some(0));
    boite.pack_start(&clavier, false, false, 0);
    let essai = gtk::Entry::new();
    essai.set_placeholder_text(Some("Essaie ton clavier ici : é à ç ù @ 1 2 3"));
    boite.pack_start(&essai, false, false, 0);
    let souci = etiquette("", "souci");
    boite.pack_start(&souci, false, false, 0);
    let commencer = gtk::Button::with_label("Commencer");
    commencer.style_context().add_class("principal");
    commencer.set_halign(gtk::Align::End);
    boite.pack_end(&commencer, false, false, 0);

    let donnees = Rc::new(donnees);
    {
        let (adresse, souci) = (adresse.clone(), souci.clone());
        nom.connect_changed(move |n| {
            let login = premier::en_login(n.text().trim());
            adresse.set_text(&format!("{}@grenos", if login.is_empty() { "ton-nom" } else { &login }));
            souci.set_text("");
        });
    }
    {
        let donnees = donnees.clone();
        clavier.connect_changed(move |c| {
            // Le clavier change tout de suite : on peut l'essayer.
            if let Some(k) = c.active().and_then(|i| donnees.claviers.get(i as usize)) {
                let mut cmd = std::process::Command::new("setxkbmap");
                cmd.arg(&k.disposition);
                if !k.variante.is_empty() {
                    cmd.arg(&k.variante);
                }
                let _ = cmd.status();
            }
        });
    }
    let terminer = {
        let (nom, clavier, souci, commencer, donnees) = (nom.clone(), clavier.clone(), souci.clone(), commencer.clone(), donnees.clone());
        move || {
            let affiche = premier::nom_affiche_sur(nom.text().trim());
            let login = premier::en_login(&affiche);
            if let Some(s) = premier::probleme(&login) {
                souci.set_text(s);
                return;
            }
            let Some(k) = clavier.active().and_then(|i| donnees.claviers.get(i as usize)).cloned() else { return };
            commencer.set_sensitive(false);
            commencer.set_label("Un instant…");
            while gtk::events_pending() {
                gtk::main_iteration();
            }
            let retenu = premier::appliquer(&login, if affiche.is_empty() { &login } else { &affiche }, &k, &dire);
            dire(&format!("nom choisi, la machine est a {retenu}@{}", premier::MACHINE));
            gtk::main_quit();
        }
    };
    let terminer = Rc::new(terminer);
    {
        let t = terminer.clone();
        commencer.connect_clicked(move |_| t());
    }
    nom.connect_activate(move |_| terminer());
    f.show_all();
    // Aucun gestionnaire de fenêtres ne tourne ici : c'est à nous de demander
    // le clavier au serveur X, sinon la personne tape dans le vide.
    if let Some(s) = f.window() {
        s.focus(gdk::ffi::GDK_CURRENT_TIME as u32);
    }
    f.present();
    nom.grab_focus();
    gtk::main();
}
