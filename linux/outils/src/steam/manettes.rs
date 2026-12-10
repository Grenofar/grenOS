//! grenos-steam-manettes — Steam Input suit le jeu au premier plan
//! (27 novembre, en Rust le 9 décembre).
//!
//! Grenofar : « en jeu de base comme Rocket League ça fonctionne, mais pas
//! sur les jeux Steam », puis « je veux que ça soit plug and play ».
//!
//! LA CAUSE (romm-tender #2695, Valve #13053) : le client Steam rattache la
//! fenêtre active à son jeu par /proc/<pid>/environ (SteamGameId), illisible
//! depuis le bac à sable de Steam Flatpak → configuration « Bureau » (vide),
//! et la manette virtuelle du jeu ne reçoit rien. PROUVÉ chez lui : avec
//! steam://forceinputappid/767560 écrit dans le tube de Steam, 11 997
//! mouvements relayés.
//!
//! CE VEILLEUR (session, grenos-veilleur) trouve le jeu Steam de la fenêtre
//! active — propriété STEAM_GAME (posée par l'overlay), sinon SteamGameId de
//! son processus (X-Resource donne le vrai pid) — et le dit à Steam.
//! SEULEMENT un jeu lancé PAR STEAM (SteamClientLaunch=1) : Rocket League
//! lancé par Heroic (umu) porte lui aussi SteamGameId, et y imposer Steam
//! Input doublerait sa manette. En quittant le jeu, il rend Steam au Bureau
//! (413080) puis relâche (0). La Big Picture (769) garde la sienne.
//!
//! ```text
//! grenos-steam-manettes              le veilleur (grenos-session)
//! grenos-steam-manettes --voir [id]  ce qu'il déciderait pour la fenêtre
//!                                    active (ou id), sans rien envoyer
//! ```

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

pub const BUREAU: u64 = 413080;
pub const STEAM_UI: u64 = 769;
pub const TUBES: [&str; 2] = [".var/app/com.valvesoftware.Steam/.steam/steam.pipe", ".steam/steam.pipe"];
pub const PIDS: [&str; 2] = [".var/app/com.valvesoftware.Steam/.steam/steam.pid", ".steam/steam.pid"];

/// SteamGameId → l'id que forceinputappid attend. Un raccourci non-Steam a un
/// id de jeu 64 bits ((appid << 32) | 0x02000000) : son appid est en haut.
pub fn id_de(valeur: &str) -> Option<u64> {
    let n: u64 = valeur.trim().parse().ok()?;
    match n {
        0 => None,
        n if n >= 1 << 32 => Some(n >> 32),
        n => Some(n),
    }
}

/// Le jeu d'un processus LANCÉ PAR STEAM : SteamOverlayGameId, SteamGameId
/// ou SteamAppId de son environnement quand SteamClientLaunch=1 y est, sinon
/// l'AppId= du « reaper SteamLaunch » parmi ses parents.
pub fn jeu_du_processus(mut pid: u32, proc: &Path) -> Option<u64> {
    let mut profondeur = 32;
    while pid > 1 && profondeur > 0 {
        profondeur -= 1;
        let env = std::fs::read(proc.join(format!("{pid}/environ"))).unwrap_or_default();
        let env: Vec<&[u8]> = env.split(|&o| o == 0).collect();
        if env.contains(&b"SteamClientLaunch=1".as_slice()) {
            for cle in [b"SteamOverlayGameId=".as_slice(), b"SteamGameId=", b"SteamAppId="] {
                for e in &env {
                    if let Some(v) = e.strip_prefix(cle) {
                        if let Some(n) = id_de(&String::from_utf8_lossy(v)) {
                            return Some(n);
                        }
                    }
                }
            }
        }
        if let Ok(cmd) = std::fs::read(proc.join(format!("{pid}/cmdline"))) {
            let arguments: Vec<&[u8]> = cmd.split(|&o| o == 0).collect();
            if arguments.contains(&b"SteamLaunch".as_slice()) {
                for a in &arguments {
                    if let Some(v) = a.strip_prefix(b"AppId=") {
                        if let Some(n) = id_de(&String::from_utf8_lossy(v)) {
                            return Some(n);
                        }
                    }
                }
            }
        }
        let stat = std::fs::read_to_string(proc.join(format!("{pid}/stat"))).ok()?;
        pid = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse().ok()?;
    }
    None
}

/// L'id à imposer à Steam pour cette fenêtre, ou None (pas un jeu de Steam).
/// La classe steam_app_<id> ne compte pas : Proton la donne aussi aux jeux
/// d'umu (Heroic), que Steam ne lance pas.
pub fn cible(steam_game: u64, jeu_pid: Option<u64>) -> Option<u64> {
    match steam_game {
        STEAM_UI => Some(STEAM_UI),
        g if g != 0 && g != BUREAU => Some(g),
        _ => jeu_pid,
    }
}

/// Ce qui est imposé à Steam, et ce qu'il faut lui écrire au changement.
#[derive(Default)]
pub struct Etat {
    pub impose: Option<u64>,
}

impl Etat {
    /// Les ids à envoyer, dans l'ordre, pour passer à `nouvelle`.
    pub fn changer(&mut self, nouvelle: Option<u64>) -> Vec<u64> {
        match (nouvelle, self.impose) {
            (Some(n), Some(i)) if n == i => Vec::new(),
            (Some(n), _) => {
                self.impose = Some(n);
                vec![n]
            }
            (None, None) => Vec::new(),
            // En quittant un jeu : le Bureau tout de suite (0 n'agit qu'au
            // changement de fenêtre suivant que Steam verrait — il n'en voit
            // pas), puis la main rendue.
            (None, Some(_)) => {
                self.impose = None;
                vec![BUREAU, 0]
            }
        }
    }
}

/// Écrit steam://forceinputappid/<ident> dans le tube de Steam. Faux si
/// Steam ne tourne pas (personne au bout : ENXIO).
pub fn envoyer(ident: u64, tubes: &[&Path]) -> bool {
    let ligne = format!("'steam' 'steam://forceinputappid/{ident}'\n");
    tubes.iter().any(|t| {
        std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(t)
            .and_then(|mut f| f.write_all(ligne.as_bytes()))
            .is_ok()
    })
}

pub fn pid_de_steam(maison: &Path) -> String {
    PIDS.iter().find_map(|p| std::fs::read_to_string(maison.join(p)).ok()).map(|t| t.trim().to_string()).unwrap_or_default()
}

/// La partie X11 : la fenêtre active, ses propriétés, le vrai pid de son
/// client par X-Resource.
pub mod x {
    use x11rb::connection::Connection;
    use x11rb::protocol::res::{self, ClientIdMask, ClientIdSpec};
    use x11rb::protocol::xproto::{AtomEnum, ChangeWindowAttributesAux, ConnectionExt, EventMask, Window};
    use x11rb::rust_connection::RustConnection;

    pub struct X {
        pub c: RustConnection,
        pub racine: Window,
        pub active: u32,
        pub steam_game: u32,
        pub wm_class: u32,
    }

    impl X {
        pub fn ouvrir() -> Result<Self, String> {
            let (c, ecran) = x11rb::connect(None).map_err(|e| format!("pas d'écran X : {e}"))?;
            let racine = c.setup().roots[ecran].root;
            let atome = |n: &str| -> Result<u32, String> {
                Ok(c.intern_atom(false, n.as_bytes()).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?.atom)
            };
            let (active, steam_game, wm_class) = (atome("_NET_ACTIVE_WINDOW")?, atome("STEAM_GAME")?, u32::from(AtomEnum::WM_CLASS));
            Ok(X { c, racine, active, steam_game, wm_class })
        }

        pub fn ecouter(&self, fenetre: Window, oui: bool) {
            let masque = if oui { EventMask::PROPERTY_CHANGE } else { EventMask::NO_EVENT };
            let _ = self.c.change_window_attributes(fenetre, &ChangeWindowAttributesAux::new().event_mask(masque));
        }

        fn propriete(&self, fenetre: Window, atome: u32) -> Option<x11rb::protocol::xproto::GetPropertyReply> {
            self.c.get_property(false, fenetre, atome, AtomEnum::ANY, 0, 64).ok()?.reply().ok()
        }

        pub fn fenetre_active(&self) -> Window {
            self.propriete(self.racine, self.active).and_then(|r| r.value32().and_then(|mut v| v.next())).unwrap_or(0)
        }

        /// Le pid du client X qui a créé la fenêtre, vu par le serveur : le
        /// vrai, celui de l'hôte, quel que soit le bac à sable du jeu.
        pub fn pid(&self, fenetre: Window) -> u32 {
            let spec = ClientIdSpec { client: fenetre, mask: ClientIdMask::LOCAL_CLIENT_PID };
            let Ok(r) = res::query_client_ids(&self.c, &[spec]) else { return 0 };
            let Ok(r) = r.reply() else { return 0 };
            r.ids.iter().find_map(|id| id.value.first().copied().filter(|p| *p > 0)).unwrap_or(0)
        }

        /// (cible, STEAM_GAME, classe, pid, jeu du processus)
        pub fn jeu(&self, fenetre: Window) -> (Option<u64>, u64, String, u32, Option<u64>) {
            if fenetre == 0 {
                return (None, 0, String::new(), 0, None);
            }
            let steam_game = self.propriete(fenetre, self.steam_game).and_then(|r| r.value32().and_then(|mut v| v.next())).unwrap_or(0) as u64;
            let classe = self.propriete(fenetre, self.wm_class)
                .map(|r| String::from_utf8_lossy(r.value.split(|&o| o == 0).next().unwrap_or_default()).into_owned())
                .unwrap_or_default();
            let pid = self.pid(fenetre);
            let jeu_pid = if pid > 0 { super::jeu_du_processus(pid, std::path::Path::new("/proc")) } else { None };
            (super::cible(steam_game, jeu_pid), steam_game, classe, pid, jeu_pid)
        }
    }
}

#[cfg(test)]
mod essais {
    use super::*;
    use crate::steam::essais::dossier;

    #[test]
    fn l_id_du_jeu() {
        assert_eq!(id_de("767560"), Some(767560));
        assert_eq!(id_de(&((3456789012u64 << 32) | 0x0200_0000).to_string()), Some(3456789012));
        assert!(id_de("0").is_none() && id_de("").is_none() && id_de("abc").is_none());
    }

    #[test]
    fn le_jeu_d_un_processus() {
        let proc = dossier("proc");
        let processus = |pid: u32, ppid: u32, env: &[u8], cmd: &[u8]| {
            let d = proc.join(pid.to_string());
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("environ"), env).unwrap();
            std::fs::write(d.join("cmdline"), cmd).unwrap();
            std::fs::write(d.join("stat"), format!("{pid} (nom (avec) parenthèses) S {ppid} 0 0")).unwrap();
        };
        processus(10, 1, b"", b"reaper\0SteamLaunch\0AppId=767560\0--\0proton");
        processus(20, 10, b"HOME=/h\0SteamClientLaunch=1\0SteamGameId=767560\0SteamAppId=767560\0SteamOverlayGameId=767560\0", b"x");
        processus(30, 20, b"HOME=/h\0", b"x");
        processus(40, 1, b"HOME=/h\0DISPLAY=:0\0", b"x");
        let raccourci = format!("SteamClientLaunch=1\0SteamAppId=0\0SteamGameId={}\0", (123u64 << 32) | 0x0200_0000);
        processus(50, 1, raccourci.as_bytes(), b"x");
        processus(60, 1, b"UMU_ID=umu-252950\0STORE=egs\0SteamAppId=252950\0SteamGameId=252950\0STEAM_COMPAT_APP_ID=252950\0", b"x");
        assert_eq!(jeu_du_processus(20, &proc), Some(767560));
        assert_eq!(jeu_du_processus(30, &proc), Some(767560), "ses parents jusqu'au reaper");
        assert_eq!(jeu_du_processus(40, &proc), None);
        assert_eq!(jeu_du_processus(50, &proc), Some(123));
        assert_eq!(jeu_du_processus(99, &proc), None);
        assert_eq!(jeu_du_processus(60, &proc), None, "Rocket League par Heroic : rien imposé");
        let _ = std::fs::remove_dir_all(proc);
    }

    #[test]
    fn la_cible_et_l_etat() {
        assert_eq!(cible(767560, Some(767560)), Some(767560));
        assert_eq!(cible(0, Some(767560)), Some(767560));
        assert_eq!(cible(0, None), None);
        assert_eq!(cible(769, None), Some(STEAM_UI));
        assert_eq!(cible(BUREAU, None), None);
        let mut e = Etat::default();
        assert!(e.changer(None).is_empty());
        assert_eq!(e.changer(Some(767560)), [767560]);
        assert!(e.changer(Some(767560)).is_empty());
        assert_eq!(e.changer(Some(252950)), [252950]);
        assert_eq!(e.changer(None), [BUREAU, 0]);
        assert!(e.changer(None).is_empty());
        assert_eq!(e.changer(Some(STEAM_UI)), [STEAM_UI]);
        assert_eq!(e.changer(None), [BUREAU, 0]);
    }

    #[test]
    fn le_tube_de_steam() {
        let d = dossier("tube");
        let tube = d.join("steam.pipe");
        let c = std::ffi::CString::new(tube.to_string_lossy().as_bytes()).unwrap();
        // SAFETY: mkfifo sur un chemin à nous.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        assert!(!envoyer(767560, &[&tube]), "personne au bout : faux, sans bloquer");
        let lecteur = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(&tube).unwrap();
        assert!(envoyer(767560, &[&d.join("absent"), &tube]));
        let mut recu = String::new();
        use std::io::Read;
        let _ = (&lecteur).read_to_string(&mut recu);
        assert_eq!(recu, "'steam' 'steam://forceinputappid/767560'\n");
        let _ = std::fs::remove_dir_all(d);
    }
}
