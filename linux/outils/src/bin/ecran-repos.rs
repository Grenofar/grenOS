//! /usr/lib/grenos/grenos-ecran-repos — éteint l'écran quand personne ne
//! touche à rien, et répond aux « n'éteins pas l'écran » des applications
//! (voir src/repos.rs).
//!
//!   grenos-ecran-repos               pendant toute la session
//!   grenos-ecran-repos --maintenant  éteint tout de suite, pour essayer
use outils::repos::{a_eteindre, minutes, x::Ecran, Demandes};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use zbus::message::Header;

/// Entre deux regards : une question au serveur X, rien d'autre tant que la
/// personne est là.
const PAS: Duration = Duration::from_secs(5);

fn dire(texte: &str) {
    let _ = Command::new("grenos-dire").arg(format!("ecran-repos : {texte}")).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Le délai choisi. `GRENOS_REPOS_SECONDES` ne sert qu'aux essais.
fn delai() -> Duration {
    match std::env::var("GRENOS_REPOS_SECONDES").ok().and_then(|s| s.parse().ok()) {
        Some(s) => Duration::from_secs(s),
        None => Duration::from_secs(u64::from(minutes()) * 60),
    }
}

#[derive(Clone)]
struct Service {
    demandes: Arc<Mutex<Demandes>>,
    eteint: Arc<AtomicBool>,
    activite: Sender<()>,
}

impl Service {
    fn demandes(&self) -> MutexGuard<'_, Demandes> {
        self.demandes.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn client(entete: &Header<'_>) -> String {
    entete.sender().map(|s| s.to_string()).unwrap_or_default()
}

#[zbus::interface(name = "org.freedesktop.ScreenSaver")]
impl Service {
    fn inhibit(&self, #[zbus(header)] entete: Header<'_>, application_name: &str, _reason_for_inhibit: &str) -> u32 {
        self.demandes().ajouter(&client(&entete), application_name)
    }

    fn un_inhibit(&self, #[zbus(header)] entete: Header<'_>, cookie: u32) {
        self.demandes().retirer(&client(&entete), cookie);
    }

    fn get_active(&self) -> bool {
        self.eteint.load(Ordering::Relaxed)
    }

    fn simulate_user_activity(&self) {
        let _ = self.activite.send(());
    }
}

fn servir(s: &Service) -> zbus::Result<zbus::blocking::Connection> {
    // Les deux chemins : la norme, et l'ancien, que Firefox et SDL essaient.
    let bus = zbus::blocking::connection::Builder::session()?
        .serve_at("/org/freedesktop/ScreenSaver", s.clone())?
        .serve_at("/ScreenSaver", s.clone())?
        .name("org.freedesktop.ScreenSaver")?
        .build()?;
    let (b, s) = (bus.clone(), s.clone());
    std::thread::spawn(move || {
        let Ok(p) = zbus::blocking::fdo::DBusProxy::new(&b) else { return };
        let Ok(departs) = p.receive_name_owner_changed() else { return };
        for d in departs {
            if let Ok(a) = d.args() {
                if a.new_owner().is_none() {
                    s.demandes().oublier(a.name());
                }
            }
        }
    });
    Ok(bus)
}

fn surveiller(e: &Ecran, s: &Service, activite: &std::sync::mpsc::Receiver<()>) -> Result<(), Box<dyn std::error::Error>> {
    let mut empeche: Option<Instant> = None;
    let pas = if delai() < 4 * PAS && !delai().is_zero() { Duration::from_secs(1) } else { PAS };
    loop {
        let delai = delai();
        if s.eteint.load(Ordering::Relaxed) && e.allume()? {
            s.eteint.store(false, Ordering::Relaxed);
            e.rendre()?;
            dire("rallume");
        }
        if !delai.is_zero() && !s.eteint.load(Ordering::Relaxed) {
            let sans_rien = e.sans_rien()?;
            // Quelqu'un est là : inutile de regarder le reste.
            if sans_rien >= (delai / 2).min(Duration::from_secs(30)) {
                if !s.demandes().aucune() || e.plein_ecran()? {
                    empeche = Some(Instant::now());
                }
                if a_eteindre(delai, sans_rien, empeche.map(|t| t.elapsed())) && e.allume()? {
                    e.eteindre()?;
                    s.eteint.store(true, Ordering::Relaxed);
                    dire(&format!("eteint, {} s sans rien", delai.as_secs()));
                }
            }
        }
        match activite.recv_timeout(pas) {
            Ok(()) => e.activite()?,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--maintenant") {
        // Le temps de lâcher la souris : son dernier mouvement rallumerait.
        std::thread::sleep(Duration::from_millis(1500));
        if let Err(e) = Ecran::ouvrir().and_then(|e| e.eteindre()) {
            eprintln!("grenos-ecran-repos : {e}");
            std::process::exit(1);
        }
        return;
    }
    let (envoi, activite) = channel();
    let s = Service { demandes: Arc::default(), eteint: Arc::default(), activite: envoi };
    // Le nom est déjà pris : un économiseur installé par la personne s'en
    // charge. On ne se bat pas avec lui.
    let _bus = match servir(&s) {
        Ok(b) => b,
        Err(e) => {
            dire(&format!("un autre s en occupe, ou pas de bus : {e}"));
            loop {
                std::thread::park();
            }
        }
    };
    match Ecran::ouvrir() {
        Ok(e) => {
            dire("pret");
            if let Err(p) = surveiller(&e, &s, &activite) {
                // Le serveur X est parti : la session se ferme.
                eprintln!("grenos-ecran-repos : {p}");
                std::process::exit(1);
            }
        }
        // Une machine virtuelle, par exemple. Les applications ont quand même
        // une réponse, donc plus d'erreurs.
        Err(e) => {
            dire(&format!("rien a eteindre : {e}"));
            loop {
                std::thread::park();
            }
        }
    }
}
