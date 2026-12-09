//! /usr/lib/grenos/grenos-steam-manettes — voir src/steam/manettes.rs.
use outils::steam::{self, manettes};
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use x11rb::connection::Connection;
use x11rb::protocol::Event;

fn dire(t: &str) {
    steam::dire("steam manettes", t);
}

fn voir(arguments: &[String]) -> i32 {
    let Ok(x) = manettes::x::X::ouvrir() else {
        eprintln!("pas d'écran X");
        return 1;
    };
    let fenetre = match arguments.first() {
        Some(a) => {
            let a = a.trim();
            let n = a.strip_prefix("0x").map(|h| u32::from_str_radix(h, 16)).unwrap_or_else(|| a.parse());
            n.unwrap_or(0)
        }
        None => x.fenetre_active(),
    };
    let (c, steam_game, classe, pid, jeu_pid) = x.jeu(fenetre);
    let verdict = c.map(|c| format!("Steam Input suit le jeu {c}")).unwrap_or_else(|| "pas un jeu Steam".into());
    println!("fenêtre {fenetre:#x} : STEAM_GAME {steam_game}, classe « {classe} », pid {pid}, jeu du processus {jeu_pid:?} → {verdict}");
    0
}

fn veiller() {
    let x = loop {
        match manettes::x::X::ouvrir() {
            Ok(x) => break x,
            Err(_) => std::thread::sleep(std::time::Duration::from_secs(5)),
        }
    };
    let maison = steam::maison();
    let tubes: Vec<PathBuf> = manettes::TUBES.iter().map(|t| maison.join(t)).collect();
    let tubes: Vec<&std::path::Path> = tubes.iter().map(PathBuf::as_path).collect();
    x.ecouter(x.racine, true);
    let mut etat = manettes::Etat::default();
    let mut suivie = 0;
    let mut steam_pid = manettes::pid_de_steam(&maison);
    let evaluer = |etat: &mut manettes::Etat, suivie: &mut u32, raison: &str| {
        let fenetre = x.fenetre_active();
        if fenetre != *suivie {
            if *suivie != 0 {
                x.ecouter(*suivie, false);
            }
            if fenetre != 0 {
                // STEAM_GAME peut être posé après que la fenêtre a pris le focus.
                x.ecouter(fenetre, true);
            }
            *suivie = fenetre;
        }
        let (c, _, classe, _, _) = x.jeu(fenetre);
        for ident in etat.changer(c) {
            if manettes::envoyer(ident, &tubes) {
                dire(&format!("{raison} : Steam Input → {ident} ({})", if classe.is_empty() { "?" } else { &classe }));
            } else {
                etat.impose = None; // Steam pas lancé : on réessaiera au prochain changement
            }
        }
        let _ = x.c.flush();
    };
    evaluer(&mut etat, &mut suivie, "démarrage");
    let fd = x.c.stream().as_raw_fd();
    loop {
        let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        // SAFETY: poll sur le descripteur de la connexion, une structure à nous.
        unsafe { libc::poll(&mut p, 1, 10_000) };
        let mut changement = false;
        loop {
            match x.c.poll_for_event() {
                Ok(Some(Event::PropertyNotify(e))) => {
                    if e.atom == x.active || e.atom == x.steam_game || e.atom == x.wm_class {
                        changement = true;
                    }
                }
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(_) => {
                    dire("connexion à l'écran perdue");
                    std::process::exit(1); // grenos-veilleur le relance
                }
            }
        }
        if changement {
            evaluer(&mut etat, &mut suivie, "fenêtre active");
        }
        // Steam relancé : il a oublié ce qu'on lui avait imposé.
        let maintenant = manettes::pid_de_steam(&maison);
        if maintenant != steam_pid {
            steam_pid = maintenant;
            etat.impose = None;
            evaluer(&mut etat, &mut suivie, "Steam relancé");
        }
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        Some("--voir") => std::process::exit(voir(&arguments[1..])),
        Some(_) => {
            eprintln!("grenos-steam-manettes [--voir [id]]");
            std::process::exit(2);
        }
        None => veiller(),
    }
}
