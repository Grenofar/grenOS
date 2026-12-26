//! /usr/lib/grenos/grenos-cles-acces-relais — la clé de sécurité
//! virtuelle : le périphérique, et rien d'autre (root ; en Rust le 10 décembre).
//!
//! Ce service (grenos-cles-acces.service) est la seule pièce qui tourne en
//! root, et il ne fait qu'une chose : pour chaque session qui se présente sur
//! son socket, il crée par /dev/uhid UN périphérique HID de type FIDO (page
//! d'usage 0xF1D0), et recopie les paquets de 64 octets dans les deux sens.
//! Il ne lit ni ne garde aucune clé. uhid permet de fabriquer N'IMPORTE QUEL
//! périphérique, un clavier compris : ici, le seul descripteur qui sort est
//! celui d'une clé FIDO, écrit en dur. Le /dev/hidrawN qui en naît est rendu
//! à la session active par 60-fido-id.rules (uaccess), comme une vraie clé.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::{Arc, Mutex};

const SOCKET: &str = "/run/grenos-cles-acces/relais.sock";
const UHID_DESTROY: u32 = 1;
const UHID_OUTPUT: u32 = 6;
const UHID_GET_REPORT: u32 = 9;
const UHID_GET_REPORT_REPLY: u32 = 10;
const UHID_CREATE2: u32 = 11;
const UHID_INPUT2: u32 = 12;
const UHID_SET_REPORT: u32 = 13;
const UHID_SET_REPORT_REPLY: u32 = 14;
const TAILLE_EVENEMENT: usize = 4 + 4372;
const BUS_USB: u16 = 0x03;

/// FIDO Alliance, CTAPHID : 64 octets en entrée, 64 en sortie.
const DESCRIPTEUR: [u8; 34] = [
    0x06, 0xD0, 0xF1, 0x09, 0x01, 0xA1, 0x01,
    0x09, 0x20, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x40, 0x81, 0x02,
    0x09, 0x21, 0x15, 0x00, 0x26, 0xFF, 0x00, 0x75, 0x08, 0x95, 0x40, 0x91, 0x02,
    0xC0,
];

fn dire(texte: &str) {
    println!("grenos-cles-acces-relais : {texte}");
}

fn evenement(genre: u32, corps: &[u8]) -> Vec<u8> {
    let mut e = genre.to_le_bytes().to_vec();
    e.extend_from_slice(corps);
    e.resize(TAILLE_EVENEMENT, 0);
    e
}

fn rembourre(o: &[u8], n: usize) -> Vec<u8> {
    let mut v = o[..o.len().min(n)].to_vec();
    v.resize(n, 0);
    v
}

/// L'événement UHID_CREATE2 de la clé de cet utilisateur.
pub fn creation(uid: u32) -> Vec<u8> {
    let mut c = rembourre("grenOS clé d'accès".as_bytes(), 128);
    c.extend(rembourre(b"grenos-cles-acces", 64));
    c.extend(rembourre(format!("uid{uid}").as_bytes(), 64));
    c.extend((DESCRIPTEUR.len() as u16).to_le_bytes());
    c.extend(BUS_USB.to_le_bytes());
    c.extend(0x1209u32.to_le_bytes());
    c.extend(0xF1D0u32.to_le_bytes());
    c.extend(0x0100u32.to_le_bytes());
    c.extend(0u32.to_le_bytes());
    c.extend(rembourre(&DESCRIPTEUR, 4096));
    evenement(UHID_CREATE2, &c)
}

/// Les sessions reliées : pour chaque compte, le numéro de sa connexion et de
/// quoi la fermer.
type Sessions = Arc<Mutex<HashMap<u32, (u64, UnixStream)>>>;

/// Cette connexion est finie : la fermer POUR DE BON.
///
/// 23 décembre. On comparait les numéros de descripteurs, or la copie gardée
/// ici n'a jamais celui d'origine : elle restait donc ouverte après une panne
/// de uhid. Le programme de la session se croyait toujours relié, ne se
/// reconnectait pas, et plus aucune clé d'accès ne marchait jusqu'au
/// redémarrage.
fn oublier(sessions: &Sessions, uid: u32, numero: u64) {
    let mut s = sessions.lock().unwrap_or_else(|e| e.into_inner());
    if s.get(&uid).is_some_and(|c| c.0 == numero) {
        if let Some((_, c)) = s.remove(&uid) {
            let _ = c.shutdown(std::net::Shutdown::Both);
        }
    }
}

fn servir(conn: UnixStream, uid: u32) {
    let uhid = std::fs::OpenOptions::new().read(true).write(true).custom_flags(libc::O_CLOEXEC).open("/dev/uhid");
    let mut fd = match uhid {
        Ok(f) => f,
        Err(e) => return dire(&format!("uhid refusé : {e}")),
    };
    if fd.write_all(&creation(uid)).is_err() {
        return dire("uhid refusé : création");
    }
    dire(&format!("clé virtuelle créée pour l'utilisateur {uid}"));
    let mut lecture = match conn.try_clone() {
        Ok(c) => c,
        Err(_) => return,
    };
    let mut ecriture = conn;
    let mut brut = vec![0u8; TAILLE_EVENEMENT];
    loop {
        let mut attente = [
            libc::pollfd { fd: lecture.as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        // SAFETY: poll sur deux descripteurs à nous.
        if unsafe { libc::poll(attente.as_mut_ptr(), 2, -1) } < 0 {
            break;
        }
        if attente[0].revents != 0 {
            let mut paquet = [0u8; 64];
            if lecture.read_exact(&mut paquet).is_err() {
                break;
            }
            let mut corps = 64u16.to_le_bytes().to_vec();
            corps.extend(rembourre(&paquet, 4096));
            if fd.write_all(&evenement(UHID_INPUT2, &corps)).is_err() {
                break;
            }
        }
        if attente[1].revents != 0 {
            let Ok(n) = fd.read(&mut brut) else { break };
            if n < 4 {
                continue;
            }
            let genre = u32::from_le_bytes([brut[0], brut[1], brut[2], brut[3]]);
            match genre {
                UHID_OUTPUT => {
                    let taille = u16::from_le_bytes([brut[4 + 4096], brut[4 + 4097]]) as usize;
                    let mut donnees = &brut[4..4 + taille.min(4096)];
                    if taille == 65 {
                        donnees = &donnees[1..]; // le numéro de rapport 0, devant
                    }
                    if donnees.len() == 64 && ecriture.write_all(donnees).is_err() {
                        break;
                    }
                }
                UHID_GET_REPORT | UHID_SET_REPORT => {
                    let id = &brut[4..8];
                    let (reponse, corps) = if genre == UHID_GET_REPORT {
                        (UHID_GET_REPORT_REPLY, [id, &5u16.to_le_bytes(), &0u16.to_le_bytes()].concat())
                    } else {
                        (UHID_SET_REPORT_REPLY, [id, &5u16.to_le_bytes()].concat())
                    };
                    let _ = fd.write_all(&evenement(reponse, &corps));
                }
                _ => {}
            }
        }
    }
    let _ = fd.write_all(&evenement(UHID_DESTROY, &[]));
    dire(&format!("clé virtuelle retirée pour l'utilisateur {uid}"));
}

fn uid_de(conn: &UnixStream) -> Option<u32> {
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut taille = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: SO_PEERCRED remplit `cred`, qui nous appartient.
    let r = unsafe { libc::getsockopt(conn.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, &mut cred as *mut _ as *mut libc::c_void, &mut taille) };
    (r == 0).then_some(cred.uid)
}

fn main() {
    if let Some(d) = std::path::Path::new(SOCKET).parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::remove_file(SOCKET);
    let serveur = match UnixListener::bind(SOCKET) {
        Ok(s) => s,
        Err(e) => {
            dire(&format!("socket refusé : {e}"));
            std::process::exit(1);
        }
    };
    let _ = std::fs::set_permissions(SOCKET, std::fs::Permissions::from_mode(0o666));
    dire(&format!("à l'écoute sur {SOCKET}"));
    let sessions: Sessions = Arc::new(Mutex::new(HashMap::new()));
    for (numero, conn) in (0u64..).zip(serveur.incoming().flatten()) {
        // Les comptes de personnes seulement (pas root, pas les services).
        let Some(uid) = uid_de(&conn).filter(|u| (1000..60000).contains(u)) else { continue };
        let Ok(garde) = conn.try_clone() else { continue };
        if let Some((_, ancienne)) = sessions.lock().unwrap_or_else(|e| e.into_inner()).insert(uid, (numero, garde)) {
            let _ = ancienne.shutdown(std::net::Shutdown::Both);
        }
        let s = sessions.clone();
        std::thread::spawn(move || {
            servir(conn, uid);
            oublier(&s, uid, numero);
        });
    }
}

#[cfg(test)]
mod essais {
    /// uhid lâche : le programme de la session doit VOIR la connexion se
    /// fermer, sinon il ne se reconnecte jamais.
    #[test]
    fn une_connexion_finie_se_ferme_des_deux_cotes() {
        use super::*;
        let sessions: Sessions = Default::default();
        let ouvrir = |numero: u64| {
            let (ici, mut chez_elle) = UnixStream::pair().unwrap();
            chez_elle.set_read_timeout(Some(std::time::Duration::from_millis(300))).unwrap();
            sessions.lock().unwrap().insert(1000, (numero, ici.try_clone().unwrap()));
            drop(ici); // la fin de `servir`
            (numero, move || chez_elle.read(&mut [0u8; 1]).ok())
        };
        let (_, mut lue) = ouvrir(1);
        assert_eq!(lue(), None, "la copie gardée retient la connexion");
        oublier(&sessions, 1000, 1);
        assert_eq!(lue(), Some(0), "fermée : elle peut se reconnecter");
        assert!(sessions.lock().unwrap().is_empty());
        // Une ancienne qui finit tard ne ferme pas la nouvelle.
        let (_, mut lue) = ouvrir(3);
        oublier(&sessions, 1000, 2);
        assert_eq!(lue(), None);
        assert_eq!(sessions.lock().unwrap().len(), 1);
    }

    #[test]
    fn la_creation_uhid() {
        let e = super::creation(1000);
        assert_eq!(e.len(), super::TAILLE_EVENEMENT);
        assert_eq!(&e[..4], &11u32.to_le_bytes());
        assert_eq!(&e[4..4 + 20], "grenOS clé d'accès".as_bytes());
        assert_eq!(&e[4 + 192..4 + 196], b"uid1");
        // rd_size, bus, vendor 0x1209, product 0xF1D0
        assert_eq!(&e[4 + 256..4 + 268], &[34, 0, 3, 0, 0x09, 0x12, 0, 0, 0xD0, 0xF1, 0, 0]);
        assert_eq!(&e[4 + 276..4 + 279], &[0x06, 0xD0, 0xF1]);
    }
}
