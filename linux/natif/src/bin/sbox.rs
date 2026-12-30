//! /usr/bin/grenos-sbox-editeur : l'éditeur de s&box, en version Linux
//! (30 décembre). La logique est dans linux/outils (src/steam/sbox.rs) ; ici,
//! l'ordre des étapes et les messages.
//!
//! ```text
//! grenos-sbox-editeur                  l'éditeur
//! grenos-sbox-editeur projet.sbproj    l'éditeur, sur ce projet
//! ```
//!
//! C'est Steam qui lance l'éditeur (la fiche 2129370 et son option de
//! lancement) : il s'ouvre et se connecte d'abord s'il est fermé.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use gtk::prelude::*;
use outils::steam::{self, sbox, sbox::Sbox};

const NOM: &str = "s&box Éditeur";
const ICONE: &str = "grenos-sbox-editeur";
const STEAM: &str = "com.valvesoftware.Steam";

fn dire(texte: &str) {
    let _ = Command::new("grenos-dire").arg(format!("sbox : {texte}")).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

fn prevenir(texte: &str) {
    // Le corps d'une notification est du balisage : « s&box » s'y échappe.
    let _ = Command::new("notify-send")
        .args(["--app-name=grenOS", &format!("--icon={ICONE}"), "--", NOM, &texte.replace('&', "&amp;").replace('<', "&lt;")])
        .stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Une fenêtre, un ou deux boutons. Vrai si on a choisi le bouton de droite.
fn demander(titre: &str, texte: &str, non: Option<&str>, oui: &str) -> bool {
    if gtk::init().is_err() {
        prevenir(&format!("{titre} {texte}"));
        return false;
    }
    let genre = if non.is_some() { gtk::MessageType::Question } else { gtk::MessageType::Info };
    let d = gtk::MessageDialog::new(None::<&gtk::Window>, gtk::DialogFlags::empty(), genre, gtk::ButtonsType::None, titre);
    d.set_title(NOM);
    d.set_icon_name(Some(ICONE));
    d.set_keep_above(true);
    d.set_position(gtk::WindowPosition::Center);
    d.set_secondary_text(Some(texte));
    if let Some(non) = non {
        d.add_button(non, gtk::ResponseType::Cancel);
    }
    d.add_button(oui, gtk::ResponseType::Ok);
    d.set_default_response(gtk::ResponseType::Ok);
    let reponse = d.run();
    d.close();
    while gtk::events_pending() {
        gtk::main_iteration();
    }
    reponse == gtk::ResponseType::Ok
}

fn montrer(titre: &str, texte: &str) {
    demander(titre, texte, None, "D'accord");
}

/// Donne une adresse ou une option à Steam, qui s'ouvre s'il est fermé.
fn a_steam(argument: &str) -> bool {
    outils::commun::lancer_sans_attendre(
        Command::new("flatpak").args(["run", STEAM, argument]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()))
}

/// Attend, au plus `secondes`. Vrai si c'est arrivé.
fn attendre(secondes: u64, mut arrive: impl FnMut() -> bool) -> bool {
    let debut = Instant::now();
    while !arrive() {
        if debut.elapsed() >= Duration::from_secs(secondes) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(700));
    }
    true
}

fn ouvert() -> bool {
    sbox::ouvert(Path::new("/proc"))
}

fn dossier_xdg(nom: &str) -> Option<PathBuf> {
    let o = Command::new("xdg-user-dir").arg(nom).output().ok()?;
    let d = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (!d.is_empty()).then(|| d.into())
}

/// Le projet demandé, en chemin complet ; Err si on ne peut pas l'ouvrir
/// (la raison est déjà à l'écran).
fn projet(argument: Option<String>, maison: &Path) -> Result<Option<PathBuf>, ()> {
    let Some(argument) = argument else { return Ok(None) };
    let Ok(p) = std::fs::canonicalize(&argument) else {
        montrer("Ce projet n'existe plus.", &argument);
        return Err(());
    };
    if !p.is_file() || !sbox::est_un_projet(&p) {
        montrer("Ce n'est pas un projet s&box.", "Un projet s&box est un fichier qui finit par « .sbproj ».");
        return Err(());
    }
    let permissions = Command::new("flatpak").args(["info", "--show-permissions", STEAM]).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    if !sbox::visible(&p, &sbox::dossiers_visibles(&permissions, maison, &dossier_xdg)) {
        dire("projet hors de ce que Steam voit");
        let ici = maison.join(sbox::FLATPAK).join("s&box projects");
        if demander("Steam ne peut pas ouvrir ce projet là où il est.",
                    "Steam n'a pas accès à ce dossier. Déplace le dossier entier du projet dans « s&box projects », puis ouvre-le de là.",
                    Some("Fermer"), "Ouvrir « s&box projects »") {
            let _ = std::fs::create_dir_all(&ici);
            outils::commun::lancer_sans_attendre(Command::new("grenos-fichiers").arg(&ici));
        }
        return Err(());
    }
    Ok(Some(p))
}

/// L'option de lancement est-elle en place ? Steam ouvert, il faut qu'il se
/// ferme une fois : il réécrit ses réglages en quittant.
fn option_en_place(racine: &Path, etat: &Path) -> bool {
    let poser = || match sbox::passe(racine, etat, &mut steam::steam_tourne) {
        Ok(fait) => fait.is_some(),
        Err(e) => {
            dire(&format!("option de lancement : {e}"));
            false
        }
    };
    if poser() {
        return true;
    }
    if !steam::steam_tourne() {
        montrer("Steam n'a pas pu être réglé pour l'éditeur.", "Ouvre Steam, connecte-toi à ton compte, ferme-le, puis réessaie.");
        return false;
    }
    if !demander("Steam doit redémarrer une fois.",
                 "grenOS doit lui indiquer la version Linux de l'éditeur, et cela ne se fait que Steam fermé. Si un jeu Steam est ouvert, quitte-le d'abord.",
                 Some("Plus tard"), "Redémarrer Steam") {
        return false;
    }
    dire("Steam se ferme pour recevoir l'option de lancement");
    a_steam("-shutdown");
    if !attendre(60, || !steam::steam_tourne()) {
        montrer("Steam ne s'est pas fermé.", "Ferme-le toi-même (menu Steam › Quitter), puis réessaie.");
        return false;
    }
    if !poser() {
        montrer("Steam n'a pas pu être réglé pour l'éditeur.", "Réessaie dans un instant.");
        return false;
    }
    true
}

fn ouvrir(argument: Option<String>) -> i32 {
    let maison = steam::maison();
    let racine = maison.join(steam::STEAM);
    let dossier = match sbox::trouver(&racine) {
        Sbox::Linux(d) => d,
        Sbox::Windows => {
            montrer("s&box est installé en version Windows.",
                    "Dans Steam : clic droit sur s&box › Propriétés › Compatibilité, décoche « Forcer l'utilisation d'un outil de compatibilité ». Steam installera la version Linux.");
            return 1;
        }
        Sbox::Absent if !racine.is_dir() => {
            montrer("Steam n'est pas installé.", "L'éditeur fait partie de s&box, un jeu Steam. Installe Steam depuis GrenLaunch › Plateformes.");
            return 1;
        }
        Sbox::Absent => {
            if demander("s&box n'est pas installé.", "L'éditeur en fait partie. Steam peut l'installer (environ 11 Go).", Some("Annuler"), "Installer avec Steam") {
                a_steam(&format!("steam://install/{}", sbox::JEU));
            }
            return 1;
        }
    };
    if !sbox::fiche_installee(&racine) {
        if demander("Il manque « s&box editor » dans Steam.", "C'est une petite fiche gratuite, de 1,5 Mo, que Steam utilise pour lancer l'éditeur. Installe-la, puis réessaie.", Some("Annuler"), "Installer avec Steam") {
            a_steam(&format!("steam://install/{}", sbox::EDITEUR));
        }
        return 1;
    }
    let Ok(projet) = projet(argument, &maison) else { return 1 };
    if ouvert() {
        // Un seul éditeur à la fois : deux prendraient 10 Go.
        if projet.is_some() {
            montrer("L'éditeur est déjà ouvert.", "Ouvre ce projet depuis l'éditeur, ou ferme l'éditeur puis réessaie.");
        } else {
            let _ = Command::new("xdotool").args(["search", "--onlyvisible", "--name", &format!("{}$", sbox::TITRE), "windowactivate"])
                .stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
        return 0;
    }
    let libre = sbox::memoire_libre(&outils::commun::lire("/proc/meminfo"));
    if let Some(ko) = libre.filter(|ko| *ko < sbox::MEMOIRE_KO) {
        let texte = format!("Il reste {} Go de mémoire et l'éditeur peut en prendre 5. Ferme un jeu ou des onglets avant, sinon le PC peut ralentir fortement.",
                            format!("{:.1}", ko as f64 / 1_048_576.0).replace('.', ","));
        if !demander("Peu de mémoire libre.", &texte, Some("Annuler"), "Ouvrir quand même") {
            return 0;
        }
    }
    if !option_en_place(&racine, &maison.join(sbox::ETAT)) {
        return 1;
    }
    if let Err(e) = sbox::deposer(&maison.join(sbox::PROJET), projet.as_deref()) {
        montrer("Le projet n'a pas pu être transmis à Steam.", &e.to_string());
        return 1;
    }
    let depart = SystemTime::now();
    prevenir(if steam::steam_tourne() { "L'éditeur s'ouvre…" } else { "Steam s'ouvre, puis l'éditeur…" });
    dire(if projet.is_some() { "ouverture avec un projet" } else { "ouverture" });
    if !a_steam(&format!("steam://rungameid/{}", sbox::EDITEUR)) {
        montrer("Steam n'a pas pu démarrer.", "Ouvre Steam une fois à la main, puis réessaie.");
        return 1;
    }
    if !attendre(120, ouvert) {
        dire("rien au bout de 2 minutes");
        montrer("L'éditeur ne s'est pas encore ouvert.", "Regarde la fenêtre de Steam : il se met peut-être à jour, ou attend ta connexion.");
        return 1;
    }
    // Un éditeur qui s'arrête tout de suite dit pourquoi dans son journal. Un
    // blanc de quelques secondes n'est pas un arrêt : c'est l'accueil qui
    // laisse la place au projet choisi.
    if attendre(20, || !ouvert()) && !attendre(8, ouvert) {
        let journal = dossier.join("logs/sbox-dev.log");
        let neuf = std::fs::metadata(&journal).and_then(|m| m.modified()).is_ok_and(|m| m >= depart);
        let raison = if neuf { sbox::raison(&outils::commun::lire(&journal)) } else { None };
        dire(&format!("arrete au demarrage : {}", raison.as_deref().unwrap_or("sans raison dans son journal")));
        montrer("L'éditeur s'est fermé tout de suite.", raison.as_deref().unwrap_or("Son journal ne dit pas pourquoi. Dans Steam : clic droit sur s&box › Propriétés › Fichiers installés › Vérifier l'intégrité."));
        return 1;
    }
    dire("ouvert");
    0
}

fn main() {
    std::process::exit(ouvrir(std::env::args().nth(1).filter(|a| !a.is_empty())));
}
