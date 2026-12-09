//! /usr/lib/grenos/grenos-alt-codes — voir src/alt_codes.rs.
//! Lancé par grenos-session (sous grenos-veilleur) ; `--codes` affiche la table.
use outils::alt_codes::{self, caractere};
use std::collections::HashMap;
use std::os::unix::io::AsRawFd;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask, KEY_PRESS_EVENT, KEY_RELEASE_EVENT};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

const XK_KP_0: u32 = 0xFFB0;

struct X {
    c: RustConnection,
    racine: u32,
    libre: Option<u8>,
}

impl X {
    fn carte(&self) -> (HashMap<u8, char>, Option<u8>) {
        let s = self.c.setup();
        let (bas, haut) = (s.min_keycode, s.max_keycode);
        let mut carte = HashMap::new();
        let mut libre = None;
        if let Ok(Ok(r)) = self.c.get_keyboard_mapping(bas, haut - bas + 1).map(|c| c.reply()) {
            let par = r.keysyms_per_keycode as usize;
            for (i, syms) in r.keysyms.chunks(par.max(1)).enumerate() {
                let touche = bas + i as u8;
                for chiffre in 0..10u32 {
                    if syms.contains(&(XK_KP_0 + chiffre)) && !carte.values().any(|&c| c == char::from_digit(chiffre, 10).unwrap()) {
                        carte.insert(touche, char::from_digit(chiffre, 10).unwrap());
                    }
                }
                // Une touche sans aucun symbole : la presser ne fait rien nulle part.
                if syms.iter().all(|&k| k == 0) {
                    libre = Some(touche);
                }
            }
        }
        (carte, libre)
    }

    /// Alt + chaque chiffre du pavé, Verr Num et Verr Maj allumés ou non.
    /// Rend vrai si une autre application tenait déjà une de ces touches.
    fn prendre(&self, carte: &HashMap<u8, char>) -> bool {
        let mut refus = false;
        for &touche in carte.keys() {
            for verrous in [ModMask::from(0u16), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
                let c = self.c.grab_key(false, self.racine, ModMask::M1 | verrous, touche, GrabMode::ASYNC, GrabMode::ASYNC);
                if c.map(|c| c.check().is_err()).unwrap_or(true) {
                    refus = true;
                }
            }
        }
        refus
    }

    fn alt_tenu(&self) -> bool {
        self.c.query_pointer(self.racine).ok().and_then(|c| c.reply().ok())
            .is_some_and(|r| u16::from(r.mask) & u16::from(ModMask::M1) != 0)
    }

    fn fausse_touche(&self) {
        if let Some(t) = self.libre {
            let _ = self.c.xtest_fake_input(KEY_PRESS_EVENT, t, 0, x11rb::NONE, 0, 0, 0);
            let _ = self.c.xtest_fake_input(KEY_RELEASE_EVENT, t, 0, x11rb::NONE, 0, 0, 0);
            let _ = self.c.flush();
        }
    }
}

fn taper(c: char) {
    // --clearmodifiers : si une touche de modification est encore tenue, elle
    // ne doit pas changer ce qui est tapé (Maj + { ne veut rien dire).
    let _ = std::process::Command::new("xdotool").args(["type", "--clearmodifiers", "--delay", "0", "--"]).arg(c.to_string())
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
}

fn traiter(x: &X, ev: &Event, carte: &HashMap<u8, char>, chiffres: &str) -> String {
    match ev {
        Event::KeyPress(e) if carte.contains_key(&e.detail) => alt_codes::ajouter(chiffres, carte[&e.detail]),
        Event::KeyRelease(e) if carte.contains_key(&e.detail) => {
            // La touche lâchée, X rend le clavier à la fenêtre active : la
            // fausse touche lui arrive, et « Alt seul » n'ouvre plus son menu.
            x.fausse_touche();
            chiffres.to_string()
        }
        _ => chiffres.to_string(),
    }
}

fn boucle() -> i32 {
    let (c, ecran) = match x11rb::connect(None) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("grenos-alt-codes : pas d'écran X ({e})");
            return 1;
        }
    };
    let racine = c.setup().roots[ecran].root;
    let mut x = X { c, racine, libre: None };
    let (carte, libre) = x.carte();
    x.libre = libre;
    if carte.is_empty() {
        eprintln!("grenos-alt-codes : aucune touche de pavé numérique sur ce clavier");
        return 1;
    }
    if x.prendre(&carte) {
        eprintln!("grenos-alt-codes : une autre application tient déjà Alt + le pavé numérique");
    }
    let fd = x.c.stream().as_raw_fd();
    let mut chiffres = String::new();
    loop {
        if !chiffres.is_empty() {
            // Un code commencé : on lit ce qui arrive, et on regarde Alt
            // toutes les 15 ms. Lâché, le caractère part.
            while let Ok(Some(ev)) = x.c.poll_for_event() {
                chiffres = traiter(&x, &ev, &carte, &chiffres);
            }
            if !x.alt_tenu() {
                let lettre = caractere(&chiffres, alt_codes::page_oem());
                chiffres.clear();
                if let Some(l) = lettre {
                    taper(l);
                }
                continue;
            }
            let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            // SAFETY: poll sur le descripteur de la connexion.
            unsafe { libc::poll(&mut p, 1, 15) };
        } else {
            match x.c.wait_for_event() {
                Ok(ev) => chiffres = traiter(&x, &ev, &carte, &chiffres),
                Err(e) => {
                    eprintln!("grenos-alt-codes : connexion à l'écran perdue ({e})");
                    return 1;
                }
            }
        }
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--codes") {
        let oem = alt_codes::page_oem();
        for n in (32..127).chain(128..256) {
            let a = caractere(&n.to_string(), oem).map(String::from).unwrap_or_default();
            let b = caractere(&format!("0{n}"), oem).map(String::from).unwrap_or_default();
            println!("Alt+{n:<4} {a}    Alt+0{n:<4} {b}");
        }
        return;
    }
    std::process::exit(boucle());
}
