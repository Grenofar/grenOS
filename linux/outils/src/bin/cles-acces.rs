//! /usr/lib/grenos/grenos-cles-acces — la clé d'accès de grenOS, côté
//! session : ce qui répond au navigateur (4 décembre, en Rust le 10 décembre).
//!
//! Lancé par grenos-session. Il se branche sur le relais root
//! (grenos-cles-acces-relais), qui lui prête une clé de sécurité virtuelle,
//! et parle CTAPHID : paquets de 64 octets, canaux, « keepalive » qui disent
//! au navigateur d'attendre pendant que la personne choisit. Les demandes
//! CTAP2 sont traitées par outils::cles_acces ; la fenêtre « Ce PC / Un
//! téléphone » est grenos-cles-acces-fenetre (JSON sur son entrée, JSON sur
//! sa sortie).

use outils::cles_acces as ca;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SOCKET: &str = "/run/grenos-cles-acces/relais.sock";

/// Le socket du relais ; GRENOS_CLES_SOCKET le remplace pour les essais.
fn socket() -> String {
    std::env::var("GRENOS_CLES_SOCKET").unwrap_or_else(|_| SOCKET.into())
}
const FENETRE: &str = "/usr/lib/grenos/grenos-cles-acces-fenetre";
const DIFFUSION: u32 = 0xFFFF_FFFF;
const PING: u8 = 0x01;
const INIT: u8 = 0x06;
const WINK: u8 = 0x08;
const CBOR: u8 = 0x10;
const CANCEL: u8 = 0x11;
const KEEPALIVE: u8 = 0x3B;
const ERROR: u8 = 0x3F;
const ERR_INVALID_CMD: u8 = 0x01;
const ERR_INVALID_LEN: u8 = 0x03;
const ERR_INVALID_SEQ: u8 = 0x04;
const ERR_CHANNEL_BUSY: u8 = 0x06;
const ERR_INVALID_CHANNEL: u8 = 0x0B;
const TAILLE_MAX: usize = 7609;

fn dire(texte: &str) {
    // Ramassé quand il finit : ce programme vit toute la session, et chaque
    // phrase y laissait un processus zombie.
    let mut c = Command::new("grenos-dire");
    c.arg(format!("cles-acces : {texte}")).stdout(Stdio::null()).stderr(Stdio::null());
    if !outils::commun::lancer_sans_attendre(&mut c) {
        eprintln!("cles-acces : {texte}");
    }
}

/// Les paquets CTAPHID d'un message : un paquet d'initialisation (57 octets
/// de données), puis des suites de 59, chacun complété à 64.
pub fn decouper(canal: u32, commande: u8, donnees: &[u8]) -> Vec<[u8; 64]> {
    let mut paquets = Vec::new();
    let mut p = [0u8; 64];
    p[..4].copy_from_slice(&canal.to_be_bytes());
    p[4] = 0x80 | commande;
    p[5..7].copy_from_slice(&(donnees.len() as u16).to_be_bytes());
    let n = donnees.len().min(57);
    p[7..7 + n].copy_from_slice(&donnees[..n]);
    paquets.push(p);
    for (seq, morceau) in donnees[n..].chunks(59).enumerate() {
        let mut p = [0u8; 64];
        p[..4].copy_from_slice(&canal.to_be_bytes());
        p[4] = seq as u8;
        p[5..5 + morceau.len()].copy_from_slice(morceau);
        paquets.push(p);
    }
    paquets
}

struct Assemblage {
    commande: u8,
    taille: usize,
    donnees: Vec<u8>,
    suite: u8,
}

struct Cle {
    ecriture: Mutex<UnixStream>,
    canaux: Mutex<HashSet<u32>>,
    en_cours: Mutex<Option<u32>>,
    annule: AtomicBool,
    etat: AtomicU8,
    fenetre: Mutex<Option<Child>>,
    chemin: std::path::PathBuf,
}

impl Cle {
    fn envoyer(&self, canal: u32, commande: u8, donnees: &[u8]) -> std::io::Result<()> {
        let mut e = self.ecriture.lock().unwrap_or_else(|e| e.into_inner());
        for p in decouper(canal, commande, donnees) {
            e.write_all(&p)?;
        }
        Ok(())
    }

    fn erreur(&self, canal: u32, code: u8) {
        let _ = self.envoyer(canal, ERROR, &[code]);
    }

    fn init(&self, canal: u32, nonce: &[u8]) {
        if nonce.len() != 8 {
            return self.erreur(canal, ERR_INVALID_LEN);
        }
        let nouveau = if canal == DIFFUSION {
            let mut o = [0u8; 4];
            let _ = getrandom::getrandom(&mut o);
            let n = u32::from_be_bytes(o) % 0xFFFF_FFFE + 1;
            self.canaux.lock().unwrap_or_else(|e| e.into_inner()).insert(n);
            n
        } else {
            canal
        };
        // Version 2 du protocole ; WINK | CBOR | NMSG (pas d'U2F).
        let mut r = nonce.to_vec();
        r.extend(nouveau.to_be_bytes());
        r.extend([2, 1, 0, 0, 0x01 | 0x04 | 0x08]);
        let _ = self.envoyer(canal, INIT, &r);
    }

    fn fermer_fenetre(&self) {
        if let Some(f) = self.fenetre.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = f.kill();
        }
    }

    fn demander(&self, question: &Value) -> Value {
        let enfant = Command::new(FENETRE).stdin(Stdio::piped()).stdout(Stdio::piped()).process_group(0).spawn();
        let mut enfant = match enfant {
            Ok(e) => e,
            Err(e) => {
                dire(&format!("fenêtre introuvable : {e}"));
                return json!({});
            }
        };
        if let Some(mut entree) = enfant.stdin.take() {
            let _ = entree.write_all(question.to_string().as_bytes());
        }
        let sortie = enfant.stdout.take();
        *self.fenetre.lock().unwrap_or_else(|e| e.into_inner()) = Some(enfant);
        let mut texte = String::new();
        if let Some(mut s) = sortie {
            let _ = s.read_to_string(&mut texte);
        }
        if let Some(mut e) = self.fenetre.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = e.wait();
        }
        serde_json::from_str(&texte).unwrap_or_else(|_| json!({}))
    }

    fn repondre(&self, donnees: &[u8]) -> (u8, Vec<u8>) {
        let Some(&commande) = donnees.first() else { return (ca::ERR_INVALID_LENGTH, Vec::new()) };
        match commande {
            ca::CMD_GET_INFO => return ca::info(),
            ca::CMD_RESET => return (ca::ERR_OPERATION_DENIED, Vec::new()),
            ca::CMD_GET_NEXT_ASSERTION => return (ca::ERR_NOT_ALLOWED, Vec::new()),
            ca::CMD_MAKE_CREDENTIAL | ca::CMD_GET_ASSERTION => {}
            _ => return (ca::ERR_INVALID_COMMAND, Vec::new()),
        }
        let demande = match ca::lire_demande(donnees) {
            Ok(d) => d,
            Err(code) => return (code, Vec::new()),
        };
        if !demande.creation && !demande.up {
            return ca::sonder(&demande, &self.chemin);
        }
        let locales = if demande.creation {
            if !demande.ids.is_empty() && !ca::cles_du_site(&demande, &self.chemin).is_empty() {
                return (ca::ERR_CREDENTIAL_EXCLUDED, Vec::new());
            }
            Vec::new()
        } else {
            ca::cles_du_site(&demande, &self.chemin)
        };
        let u = &demande.utilisateur;
        let compte = u.t("displayName").and_then(ca::Cbor::texte).filter(|t| !t.is_empty())
            .or_else(|| u.t("name").and_then(ca::Cbor::texte)).unwrap_or("");
        let question = json!({
            "genre": if demande.creation { "mc" } else { "ga" },
            "site": demande.site,
            "compte": compte,
            "pc": demande.creation || !locales.is_empty(),
            "cles": locales.iter().map(|c| json!({"nom": c["utilisateur"]["nom"].as_str().unwrap_or(""), "affiche": c["utilisateur"]["affiche"].as_str().unwrap_or("")})).collect::<Vec<_>>(),
            "requete": donnees.iter().map(|b| format!("{b:02x}")).collect::<String>(),
        });
        self.etat.store(2, Ordering::SeqCst);
        dire(&format!("demande de {} pour {}", if demande.creation { "création" } else { "connexion" }, demande.site));
        let choix = self.demander(&question);
        self.etat.store(1, Ordering::SeqCst);
        if self.annule.load(Ordering::SeqCst) {
            return (ca::ERR_KEEPALIVE_CANCEL, Vec::new());
        }
        match choix["choix"].as_str() {
            Some("pc") => {
                let uv = choix["uv"].as_bool().unwrap_or(false);
                if demande.creation {
                    dire(&format!("clé créée sur ce PC pour {}", demande.site));
                    return ca::creer(&demande, uv, &self.chemin);
                }
                let index = choix["cle"].as_u64().unwrap_or(0) as usize;
                let Some(cle) = locales.get(index) else { return (ca::ERR_INVALID_PARAMETER, Vec::new()) };
                dire(&format!("connexion avec une clé de ce PC à {}", demande.site));
                ca::signer(&demande, cle, true, uv, &self.chemin)
            }
            Some("telephone") => {
                let reponse = choix["reponse"].as_str().and_then(ca::dehex).unwrap_or_default();
                let Some((&statut, corps)) = reponse.split_first() else { return (ca::ERR_OTHER, Vec::new()) };
                ca::retenir_reponse_du_telephone(&demande, &reponse, &self.chemin);
                dire(&format!("réponse du téléphone pour {} (statut {statut})", demande.site));
                (statut, corps.to_vec())
            }
            _ => (ca::ERR_OPERATION_DENIED, Vec::new()),
        }
    }

    fn message(self: &Arc<Self>, canal: u32, commande: u8, donnees: Vec<u8>) {
        match commande {
            PING => {
                let _ = self.envoyer(canal, PING, &donnees);
            }
            WINK => {
                let _ = self.envoyer(canal, WINK, &[]);
            }
            CBOR => {
                {
                    let mut e = self.en_cours.lock().unwrap_or_else(|e| e.into_inner());
                    if e.is_some() {
                        return self.erreur(canal, ERR_CHANNEL_BUSY);
                    }
                    *e = Some(canal);
                }
                self.annule.store(false, Ordering::SeqCst);
                self.etat.store(1, Ordering::SeqCst);
                let moi = self.clone();
                std::thread::spawn(move || {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| moi.repondre(&donnees)));
                    let (mut statut, mut corps) = r.unwrap_or_else(|_| {
                        dire("erreur imprévue");
                        (ca::ERR_OTHER, Vec::new())
                    });
                    if moi.annule.load(Ordering::SeqCst) {
                        (statut, corps) = (ca::ERR_KEEPALIVE_CANCEL, Vec::new());
                    }
                    *moi.en_cours.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    let mut r = vec![statut];
                    r.append(&mut corps);
                    let _ = moi.envoyer(canal, CBOR, &r);
                });
                // KEEPALIVE toutes les 100 ms tant que la demande n'a pas de réponse.
                let moi = self.clone();
                std::thread::spawn(move || loop {
                    std::thread::sleep(Duration::from_millis(100));
                    if *moi.en_cours.lock().unwrap_or_else(|e| e.into_inner()) != Some(canal) {
                        return;
                    }
                    if moi.envoyer(canal, KEEPALIVE, &[moi.etat.load(Ordering::SeqCst)]).is_err() {
                        return;
                    }
                });
            }
            _ => self.erreur(canal, ERR_INVALID_CMD),
        }
    }

    fn boucle(self: &Arc<Self>, mut lecture: UnixStream) {
        let mut assemblages: HashMap<u32, (Assemblage, Instant)> = HashMap::new();
        let mut p = [0u8; 64];
        while lecture.read_exact(&mut p).is_ok() {
            let canal = u32::from_be_bytes([p[0], p[1], p[2], p[3]]);
            if p[4] & 0x80 != 0 {
                let commande = p[4] & 0x7F;
                let taille = u16::from_be_bytes([p[5], p[6]]) as usize;
                if commande == CANCEL {
                    if *self.en_cours.lock().unwrap_or_else(|e| e.into_inner()) == Some(canal) {
                        self.annule.store(true, Ordering::SeqCst);
                        self.fermer_fenetre();
                    }
                    continue;
                }
                if commande == INIT {
                    assemblages.remove(&canal);
                    self.init(canal, &p[7..7 + taille.min(57)]);
                    continue;
                }
                if canal != DIFFUSION && !self.canaux.lock().unwrap_or_else(|e| e.into_inner()).contains(&canal) {
                    self.erreur(canal, ERR_INVALID_CHANNEL);
                    continue;
                }
                if taille > TAILLE_MAX {
                    self.erreur(canal, ERR_INVALID_LEN);
                    continue;
                }
                assemblages.insert(canal, (Assemblage { commande, taille, donnees: p[7..7 + taille.min(57)].to_vec(), suite: 0 }, Instant::now()));
            } else {
                let Some((a, _)) = assemblages.get_mut(&canal) else { continue };
                if p[4] != a.suite {
                    assemblages.remove(&canal);
                    self.erreur(canal, ERR_INVALID_SEQ);
                    continue;
                }
                a.suite += 1;
                let n = (a.taille - a.donnees.len()).min(59);
                a.donnees.extend_from_slice(&p[5..5 + n]);
            }
            if assemblages.get(&canal).is_some_and(|(a, _)| a.donnees.len() >= a.taille) {
                if let Some((a, _)) = assemblages.remove(&canal) {
                    self.message(canal, a.commande, a.donnees);
                }
            }
        }
    }
}

fn main() {
    let mut attente = 1u64;
    loop {
        let conn = match UnixStream::connect(socket()) {
            Ok(c) => c,
            Err(_) => {
                std::thread::sleep(Duration::from_secs(attente));
                attente = (attente * 2).min(30);
                continue;
            }
        };
        attente = 1;
        dire("clé d'accès prête");
        let Ok(ecriture) = conn.try_clone() else { continue };
        let cle = Arc::new(Cle {
            ecriture: Mutex::new(ecriture), canaux: Mutex::new(HashSet::new()), en_cours: Mutex::new(None),
            annule: AtomicBool::new(false), etat: AtomicU8::new(1), fenetre: Mutex::new(None), chemin: ca::fichier(),
        });
        cle.boucle(conn);
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn le_decoupage_ctaphid() {
        let d: Vec<u8> = (0..200u8).collect();
        let p = decouper(0x0102_0304, CBOR, &d);
        assert_eq!(p.len(), 4, "57 + 59 + 59 + 25");
        assert_eq!(&p[0][..7], &[1, 2, 3, 4, 0x90, 0, 200]);
        assert_eq!(&p[0][7..], &d[..57]);
        assert_eq!(p[1][4], 0);
        assert_eq!(&p[1][5..], &d[57..116]);
        assert_eq!(p[3][4], 2);
        assert_eq!(&p[3][5..30], &d[175..]);
        assert!(p[3][30..].iter().all(|&o| o == 0));
        assert_eq!(decouper(1, PING, &[]).len(), 1);
    }
}
