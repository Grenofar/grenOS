//! /usr/lib/grenos/grenos-sober-manettes — voir src/sober.rs.
use outils::{sober, steam};

fn main() {
    let m = steam::maison();
    let (config, etat) = (m.join(sober::CONFIG), m.join(sober::ETAT));
    let passe = || sober::passe(&config, &etat, &mut sober::sober_tourne);
    if std::env::args().nth(1).as_deref() == Some("--une-fois") {
        match passe() {
            Ok(r) => println!("{}", r.unwrap_or("à refaire (Sober ouvert ou jamais lancé)")),
            Err(e) => {
                eprintln!("grenos: sober manettes : {e}, rien n'est écrit");
                std::process::exit(1);
            }
        }
        return;
    }
    let mut dernier = String::new();
    loop {
        match passe() {
            Ok(Some(_)) => return,
            Ok(None) => {}
            Err(e) if e != dernier => {
                eprintln!("grenos: sober manettes : {e}, rien n'est écrit");
                dernier = e;
            }
            Err(_) => {}
        }
        std::thread::sleep(std::time::Duration::from_secs(30));
    }
}
