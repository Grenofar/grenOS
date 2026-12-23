//! Le PC qui gère : la liste des serveurs, et une connexion SSH vivante par
//! serveur, sur laquelle tout passe (voir `api`).

use crate::appairage::{adresse_valable, cle_publique, hexa, Trouve};
use crate::commun::{ecrire, lire, maison, programme, t};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Serveur {
    pub id: String,
    pub nom: String,
    pub adresse: String,
    pub port: u16,
    pub utilisateur: String,
    pub cle_hote: String,
    pub commande: String,
    pub systeme: String,
    /// Les autres chemins vers lui : son adresse dans son réseau, le passage de
    /// son mesh. On essaie tous ceux qui répondent.
    #[serde(default)]
    pub voies: Vec<(String, u16)>,
}

pub fn dossier() -> PathBuf {
    if let Some(d) = std::env::var_os("GRENSERVEURS_DOSSIER") {
        return d.into();
    }
    if cfg!(windows) {
        PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("GrenServeurs")
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| maison().join(".config")).join("grenos/serveurs")
    }
}

pub fn liste() -> Vec<Serveur> {
    serde_json::from_str(&lire(dossier().join("serveurs.json"))).unwrap_or_default()
}

fn enregistrer(v: &[Serveur]) -> Result<(), String> {
    let d = dossier();
    ecrire(d.join("serveurs.json"), &serde_json::to_string_pretty(v).map_err(|e| e.to_string())?, true).map_err(|e| e.to_string())?;
    // Une ligne par serveur, sous son identifiant et non son adresse : la clé
    // reste vérifiée même quand la box donne une autre adresse au serveur.
    let connus: String = v.iter().map(|s| format!("{} {}\n", s.id, s.cle_hote)).collect();
    ecrire(d.join("connus"), &connus, true).map_err(|e| e.to_string())
}

/// Par son nom ou son identifiant.
pub fn trouver(nom: &str) -> Result<Serveur, String> {
    let v = liste();
    v.iter().find(|s| s.id == nom || s.nom.eq_ignore_ascii_case(nom)).cloned().ok_or_else(|| {
        let noms = v.iter().map(|s| s.nom.as_str()).collect::<Vec<_>>().join(", ");
        format!("{} « {nom} ».{}", t("No server called", "Aucun serveur ne s'appelle"), if noms.is_empty() { String::new() } else { format!(" ({noms})") })
    })
}

/// La clé publique de ce PC ; la paire est créée à la première demande.
pub fn ma_cle() -> Result<String, String> {
    let f = dossier().join("cle");
    if !f.exists() {
        std::fs::create_dir_all(dossier()).map_err(|e| e.to_string())?;
        let bien = programme(&outil("ssh-keygen")).args(["-q", "-t", "ed25519", "-N", "", "-C", "grenserveurs", "-f"]).arg(&f)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        if !bien {
            return Err(t("The SSH key couldn't be created: is the OpenSSH client installed?", "La clé SSH n'a pas pu être créée : le client OpenSSH est-il installé ?").into());
        }
    }
    cle_publique(&lire(f.with_extension("pub"))).ok_or("clé illisible".into())
}

/// La clé de ce PC à cette personne seulement : ssh refuse de s'en servir si un
/// autre compte peut la lire. Un dossier hors du profil, une sauvegarde remise
/// en place suffisent à l'ouvrir.
#[cfg(unix)]
fn proteger_cle() -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dossier().join("cle"), std::fs::Permissions::from_mode(0o600)).is_ok()
}

#[cfg(windows)]
fn proteger_cle() -> bool {
    let f = dossier().join("cle").to_string_lossy().into_owned();
    let Some(moi) = crate::commun::mon_sid() else { return false };
    // D'abord oublier les droits ajoutés un par un, puis ceux du dossier.
    crate::commun::reussit("icacls", &[&f, "/reset"]) && crate::commun::reussit("icacls", &[&f, "/inheritance:r", "/grant:r", &format!("*{moi}:F")])
}

/// Le client OpenSSH. Celui de Windows par son chemin : Git en apporte un
/// autre, qui lit les chemins autrement.
fn outil(nom: &str) -> String {
    if cfg!(windows) {
        let p = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32\\OpenSSH").join(format!("{nom}.exe"));
        if p.exists() {
            return p.to_string_lossy().into_owned();
        }
    }
    nom.into()
}

/// Ajoute (ou remplace : le même serveur a la même clé) un serveur.
pub fn garder(tr: Trouve) -> Result<Serveur, String> {
    if !adresse_valable(&tr.adresse) || tr.utilisateur.starts_with('-') || tr.utilisateur.is_empty() || tr.commande.contains(['\n', '\r']) {
        return Err("Ce serveur s'est mal présenté.".into());
    }
    use sha2::Digest;
    let id = format!("s{}", &hexa(&sha2::Sha256::digest(tr.cle_hote.as_bytes()))[..12]);
    let mut v = liste();
    v.retain(|s| s.id != id);
    let mut nom = tr.nom.clone();
    let mut n = 2;
    while v.iter().any(|s| s.nom.eq_ignore_ascii_case(&nom)) {
        nom = format!("{}-{n}", tr.nom);
        n += 1;
    }
    let s = Serveur { id, nom, adresse: tr.adresse, port: tr.port, utilisateur: tr.utilisateur, cle_hote: tr.cle_hote, commande: tr.commande, systeme: tr.systeme, voies: tr.voies };
    v.push(s.clone());
    enregistrer(&v)?;
    Ok(s)
}

pub fn ajouter_par_code(code: &str, adresse: Option<&str>, port: Option<u16>) -> Result<Serveur, String> {
    let mut tr = crate::appairage::rejoindre(code, adresse, &ma_cle()?, &crate::commun::nom_machine())?;
    if let Some(p) = port {
        tr.port = p;
    }
    garder(tr)
}

/// Avec le « lien » que `grenserveur autoriser` affiche sur le serveur.
pub fn ajouter_par_lien(lien: &str, adresse: &str, port: Option<u16>) -> Result<Serveur, String> {
    let refus = || t("This link isn't complete: copy the whole line.", "Ce lien n'est pas complet : copie toute la ligne.").to_string();
    let l: String = lien.split_whitespace().collect();
    if l.len() % 2 != 0 || !l.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(refus());
    }
    let octets: Vec<u8> = (0..l.len() / 2).filter_map(|i| u8::from_str_radix(&l[2 * i..2 * i + 2], 16).ok()).collect();
    let d: Value = serde_json::from_slice(&octets).map_err(|_| refus())?;
    let x = |k: &str| d[k].as_str().unwrap_or("").to_string();
    garder(Trouve {
        adresse: adresse.trim().into(),
        nom: crate::commun::nom_propre(&x("nom")).ok_or_else(refus)?,
        cle_hote: cle_publique(&x("cle_hote")).ok_or_else(refus)?,
        port: port.or(d["port"].as_u64().and_then(|p| u16::try_from(p).ok())).unwrap_or(22),
        utilisateur: x("utilisateur"), commande: x("commande"), systeme: x("systeme"), voies: Vec::new(),
    })
}

pub fn retirer(id: &str) -> Result<(), String> {
    let mut v = liste();
    v.retain(|s| s.id != id);
    enregistrer(&v)?;
    crate::activite::oublier(&dossier(), id);
    Ok(())
}

pub fn modifier(id: &str, nom: Option<&str>, adresse: Option<&str>, port: Option<u16>) -> Result<Serveur, String> {
    let mut v = liste();
    if let Some(n) = nom {
        let n = crate::commun::nom_propre(n).ok_or("Ce nom est vide.")?;
        if v.iter().any(|s| s.id != id && s.nom.eq_ignore_ascii_case(&n)) {
            return Err("Un autre serveur porte déjà ce nom.".into());
        }
        v.iter_mut().filter(|s| s.id == id).for_each(|s| s.nom = n.clone());
    }
    if let Some(a) = adresse.map(str::trim) {
        if !adresse_valable(a) {
            return Err("Cette adresse n'est pas valable.".into());
        }
        v.iter_mut().filter(|s| s.id == id).for_each(|s| s.adresse = a.into());
    }
    if let Some(p) = port {
        v.iter_mut().filter(|s| s.id == id).for_each(|s| s.port = p);
    }
    enregistrer(&v)?;
    trouver(id)
}

/// ssh, avec NOS fichiers et rien de ceux de la personne : sa configuration
/// ne change pas la nôtre, et inversement.
fn ssh(s: &Serveur, options: &[&str]) -> Command {
    let mut k = programme(&outil("ssh"));
    k.args(arguments(s, options));
    k
}

/// Notre programme, sur ce serveur. Un Windows peut avoir choisi PowerShell
/// pour ses connexions SSH : « "C:\\Program Files\\…" api » n'y lance rien. Par
/// `cmd /c`, la même ligne marche dans les deux.
fn commande(s: &Serveur, suite: &str) -> String {
    let par = if s.systeme == "windows" && s.commande.starts_with('"') { "cmd /c " } else { "" };
    format!("{par}{} {suite}", s.commande)
}

fn arguments(s: &Serveur, options: &[&str]) -> Vec<String> {
    let d = dossier();
    // Entre guillemets, et avec des / : ssh coupe ses options aux espaces, et
    // « C:\Users\Jean Dupont » en a.
    let chemin = |n: &str| d.join(n).to_string_lossy().replace('\\', "/");
    let mut a: Vec<String> = vec!["-F".into(), if cfg!(windows) { "NUL".into() } else { "/dev/null".into() }];
    for o in [
        format!("IdentityFile=\"{}\"", chemin("cle")), "IdentitiesOnly=yes".into(), "PreferredAuthentications=publickey".into(),
        format!("UserKnownHostsFile=\"{}\"", chemin("connus")), "GlobalKnownHostsFile=none".into(), "StrictHostKeyChecking=yes".into(),
        "HostKeyAlgorithms=ssh-ed25519".into(), "UpdateHostKeys=no".into(), "CheckHostIP=no".into(),
        format!("HostKeyAlias={}", s.id), "ConnectTimeout=6".into(), "ServerAliveInterval=15".into(), "ServerAliveCountMax=3".into(),
        "BatchMode=yes".into(), "LogLevel=ERROR".into(), "ForwardAgent=no".into(), "ForwardX11=no".into(),
    ] {
        a.extend(["-o".into(), o]);
    }
    a.extend(options.iter().map(|o| o.to_string()));
    a.extend(["-p".into(), s.port.to_string(), "-l".into(), s.utilisateur.clone(), "--".into(), s.adresse.clone()]);
    a
}

/// Un vrai terminal sur le serveur, dans celui de la personne. Dans une fenêtre
/// ouverte pour ça (`seule`), une connexion ratée laisse le temps de lire
/// pourquoi : sinon la fenêtre se referme d'un coup.
pub fn terminal(s: &Serveur, seule: bool) -> i32 {
    // Par le chemin qui répond aujourd'hui, pas forcément le dernier connu.
    let joint = Liens::default().vers(&s.id).map(|l| l.fermer());
    let s = trouver(&s.id).unwrap_or_else(|_| s.clone());
    let code = match joint {
        Ok(()) => Command::new(outil("ssh")).args(arguments(&s, &["-t"])).status().map(|x| x.code().unwrap_or(1)).unwrap_or(127),
        Err(e) => {
            crate::commun::non(&format!("{} : {e}", s.nom));
            255
        }
    };
    if seule && matches!(code, 127 | 255) {
        println!("\n{}", t("Press Enter to close.", "Appuie sur Entrée pour fermer."));
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    code
}

/// `programme` : notre `grenserveur`, qui tient la fenêtre.
#[cfg(windows)]
pub fn fenetre_terminal(s: &Serveur, programme: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // CREATE_NEW_CONSOLE : Windows ouvre sa fenêtre de terminal.
    Command::new(programme).args(["ssh", &s.id, "--fenetre"]).creation_flags(0x10).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(unix)]
pub fn fenetre_terminal(s: &Serveur, programme: &str) -> Result<(), String> {
    Command::new("x-terminal-emulator").args(["-e", programme, "ssh", &s.id, "--fenetre"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map(|_| ()).map_err(|_| "Aucun terminal n'est installé sur ce PC.".into())
}

fn cle_refusee() -> String {
    t("The server no longer recognizes this PC. Link it again with a new code.", "Le serveur ne reconnaît plus ce PC. Relie-le avec un nouveau code.").into()
}

/// ssh écarte notre clé parce que d'autres comptes peuvent la lire. Il dit
/// ensuite « permission denied », comme si le serveur nous avait oubliés.
fn cle_ouverte(brut: &str) -> bool {
    let b = brut.to_lowercase();
    ["unprotected private key", "too open", "bad permissions", "bad owner"].iter().any(|x| b.contains(x))
}

/// Ce que ssh a dit, en français, pour quelqu'un qui n'est pas du métier.
fn expliquer(s: &Serveur, brut: &str) -> String {
    let b = brut.to_lowercase();
    if b.contains("host key verification failed") || b.contains("identification has changed") || b.contains("no matching host key") {
        t("This isn't the same machine any more: its key changed. If you reinstalled it, link it again with a new code.", "Ce n'est plus la même machine : sa clé a changé. Si tu l'as réinstallée, relie-la avec un nouveau code.").into()
    } else if cle_ouverte(brut) {
        t("This PC's key can be read by other accounts, and SSH refuses it.", "La clé de ce PC peut être lue par d'autres comptes, et SSH la refuse.").into()
    } else if b.contains("permission denied") {
        cle_refusee()
    } else if b.contains("refused") || b.contains("timed out") || b.contains("no route") || b.contains("unreachable") || b.contains("resolve") || b.contains("closed") || b.contains("reset") {
        format!("{} ({}).", t("Off, or its address changed", "Éteint, ou son adresse a changé"), s.adresse)
    } else if b.trim().is_empty() {
        t("The connection was lost.", "La connexion s'est coupée.").into()
    } else {
        brut.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("").trim().into()
    }
}

// ---- Une connexion vivante ---------------------------------------------------------

pub struct Lien {
    serveur: Serveur,
    enfant: Mutex<Child>,
    entree: Mutex<ChildStdin>,
    attentes: Mutex<HashMap<u64, Sender<Value>>>,
    numero: AtomicU64,
    mort: AtomicBool,
    erreurs: Mutex<String>,
}

/// Retient les chemins que le serveur annonce. Une adresse vide est celle d'un
/// routeur qui ne sait pas la sienne : on garde celle qu'on lui connaissait.
fn noter_voies(id: &str, annoncees: &Value) {
    let Ok(a) = serde_json::from_value::<Vec<(String, u16)>>(annoncees.clone()) else { return };
    let mut v = liste();
    let Some(s) = v.iter_mut().find(|s| s.id == id) else { return };
    let connues: Vec<(String, u16)> = std::iter::once((s.adresse.clone(), s.port)).chain(s.voies.clone()).collect();
    let neuves = completer(&connues, a);
    if !neuves.is_empty() && neuves != s.voies {
        s.voies = neuves;
        let _ = enregistrer(&v);
    }
}

fn completer(connues: &[(String, u16)], annoncees: Vec<(String, u16)>) -> Vec<(String, u16)> {
    let siennes: Vec<String> = annoncees.iter().map(|x| x.0.clone()).filter(|x| !x.is_empty()).collect();
    annoncees.into_iter().filter_map(|(a, p)| {
        let a = if a.is_empty() { connues.iter().find(|c| c.1 == p && !siennes.contains(&c.0)).map(|c| c.0.clone())? } else { a };
        (adresse_valable(&a) && p > 0).then_some((a, p))
    }).take(12).collect()
}

/// Ces chemins, à mesure qu'ils répondent. Le premier, l'habituel, a une petite
/// avance : s'il va bien, on n'attend pas ceux qui ne mènent plus nulle part.
fn repondent(voies: &[(String, u16)]) -> impl Iterator<Item = (String, u16)> {
    use std::net::{TcpStream, ToSocketAddrs};
    let (tx, rx) = channel();
    for (i, v) in voies.iter().cloned().enumerate() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(if i == 0 { 0 } else { 300 }));
            let adresse = (v.0.as_str(), v.1).to_socket_addrs().ok().and_then(|mut a| a.next());
            if adresse.is_some_and(|a| TcpStream::connect_timeout(&a, Duration::from_millis(2500)).is_ok()) {
                let _ = tx.send(v);
            }
        });
    }
    rx.into_iter()
}

impl Lien {
    /// La connexion à ce serveur, par le premier chemin qui mène vraiment à lui.
    /// Deux réseaux peuvent avoir la même adresse : c'est sa clé qui dit que
    /// c'est lui, jamais l'adresse.
    pub fn ouvrir(s: &Serveur) -> Result<Arc<Lien>, String> {
        let mut voies = vec![(s.adresse.clone(), s.port)];
        s.voies.iter().for_each(|v| if !voies.contains(v) { voies.push(v.clone()) });
        if voies.len() == 1 {
            return Lien::ouvrir_par(s);
        }
        let (mut refus, mut autre) = (None, None);
        for (adresse, port) in repondent(&voies) {
            let essai = Serveur { adresse, port, ..s.clone() };
            match Lien::ouvrir_par(&essai) {
                Ok(l) => {
                    if (&essai.adresse, essai.port) != (&s.adresse, s.port) {
                        let _ = modifier(&s.id, None, Some(&essai.adresse), Some(essai.port));
                    }
                    return Ok(l);
                }
                Err(e) if e == cle_refusee() => refus = Some(e),
                Err(e) => autre = Some(e),
            }
        }
        Err(refus.or(autre).unwrap_or_else(|| expliquer(s, "connection timed out")))
    }

    fn ouvrir_par(s: &Serveur) -> Result<Arc<Lien>, String> {
        match Lien::essayer(s) {
            Err(brut) if cle_ouverte(&brut) && proteger_cle() => Lien::essayer(s),
            r => r,
        }.map_err(|brut| expliquer(s, &brut))
    }

    /// L'erreur est ce que ssh a dit, tel quel.
    fn essayer(s: &Serveur) -> Result<Arc<Lien>, String> {
        let mut enfant = ssh(s, &["-T"]).arg(commande(s, "api")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
            .map_err(|e| format!("{} ({e})", t("The OpenSSH client is missing", "Le client OpenSSH manque")))?;
        let (entree, sortie, erreurs) = (enfant.stdin.take().ok_or("ssh")?, enfant.stdout.take().ok_or("ssh")?, enfant.stderr.take().ok_or("ssh")?);
        let (tx, rx) = channel();
        let l = Arc::new(Lien {
            serveur: s.clone(), enfant: Mutex::new(enfant), entree: Mutex::new(entree), attentes: Mutex::new(HashMap::from([(0, tx)])),
            numero: AtomicU64::new(1), mort: AtomicBool::new(false), erreurs: Mutex::new(String::new()),
        });
        let l2 = l.clone();
        let fil_erreurs = std::thread::spawn(move || {
            for x in BufReader::new(erreurs).lines().map_while(Result::ok) {
                let mut e = l2.erreurs.lock().unwrap_or_else(|e| e.into_inner());
                if e.len() < 4096 {
                    e.push_str(&x);
                    e.push('\n');
                }
            }
        });
        let l2 = l.clone();
        std::thread::spawn(move || {
            for x in BufReader::new(sortie).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&x) else { continue };
                let id = v["id"].as_u64().unwrap_or(u64::MAX);
                let mut a = l2.attentes.lock().unwrap_or_else(|e| e.into_inner());
                let derniere = ["sortie", "terminal", "secret"].iter().all(|k| v.get(k).is_none());
                if let Some(tx) = a.get(&id) {
                    let _ = tx.send(v);
                }
                if derniere {
                    a.remove(&id);
                }
            }
            // Les erreurs d'abord : celui qui attend les lira.
            let _ = fil_erreurs.join();
            l2.mort.store(true, Ordering::SeqCst);
            l2.attentes.lock().unwrap_or_else(|e| e.into_inner()).clear();
            let _ = l2.enfant.lock().unwrap_or_else(|e| e.into_inner()).wait();
        });
        // Le serveur salue (« id 0 ») : la connexion est faite, la clé est bonne.
        // Un Windows 11 qui lance notre programme pour la première fois l'examine
        // d'abord : trente secondes, vu le 23 décembre.
        match rx.recv_timeout(Duration::from_secs(45)) {
            Ok(_) => Ok(l),
            Err(_) => {
                l.fermer();
                let brut = l.erreurs.lock().unwrap_or_else(|e| e.into_inner()).clone();
                Err(brut)
            }
        }
    }

    fn pourquoi(&self) -> String {
        expliquer(&self.serveur, &self.erreurs.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn vivant(&self) -> bool {
        !self.mort.load(Ordering::SeqCst)
    }

    pub fn fermer(&self) {
        let _ = self.enfant.lock().unwrap_or_else(|e| e.into_inner()).kill();
    }

    /// Envoie, et rend (numéro, réponses). Le numéro sert à répondre à la
    /// commande (`entree`) ou à l'arrêter (`arreter`).
    pub fn envoyer(&self, op: &str, mut v: Value) -> Result<(u64, Receiver<Value>), String> {
        let id = self.numero.fetch_add(1, Ordering::SeqCst);
        v["op"] = json!(op);
        v["id"] = json!(id);
        let (tx, rx) = channel();
        self.attentes.lock().unwrap_or_else(|e| e.into_inner()).insert(id, tx);
        let mut e = self.entree.lock().unwrap_or_else(|e| e.into_inner());
        if !self.vivant() || e.write_all(format!("{v}\n").as_bytes()).and_then(|_| e.flush()).is_err() {
            self.attentes.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
            return Err(self.pourquoi());
        }
        Ok((id, rx))
    }

    /// Un message sans réponse : `entree`, `arreter`.
    pub fn signaler(&self, op: &str, mut v: Value) {
        v["op"] = json!(op);
        let mut e = self.entree.lock().unwrap_or_else(|e| e.into_inner());
        let _ = e.write_all(format!("{v}\n").as_bytes()).and_then(|_| e.flush());
    }

    pub fn demander(&self, op: &str, v: Value) -> Result<Value, String> {
        let quoi = crate::activite::quoi(op, &v);
        let r = self.attendre(op, v);
        crate::activite::noter(&self.serveur, op, quoi, r.is_ok(), r.as_ref().ok().filter(|_| op == "etat"));
        r
    }

    fn attendre(&self, op: &str, v: Value) -> Result<Value, String> {
        let (_, rx) = self.envoyer(op, v)?;
        match rx.recv_timeout(Duration::from_secs(60)) {
            Ok(r) => match r["erreur"].as_str() {
                Some(e) => Err(e.into()),
                None => {
                    if op == "etat" {
                        noter_voies(&self.serveur.id, &r["ok"]["voies"]);
                    }
                    Ok(r["ok"].clone())
                }
            },
            Err(RecvTimeoutError::Timeout) => Err(t("The server is taking too long to answer.", "Le serveur met trop longtemps à répondre.").into()),
            Err(_) => Err(self.pourquoi()),
        }
    }

    /// Une opération qui parle en route. Rend (code, dossier final).
    pub fn suivre(&self, op: &str, v: Value, commence: impl FnOnce(u64), mut dire: impl FnMut(&str)) -> Result<(i32, Option<String>), String> {
        self.suivre_tout(op, v, commence, |r| if let Some(x) = r["sortie"].as_str() { dire(x) })
    }

    /// Chaque message en route, avec ceux d'un terminal : « terminal », « secret ».
    pub fn suivre_tout(&self, op: &str, v: Value, commence: impl FnOnce(u64), dire: impl FnMut(&Value)) -> Result<(i32, Option<String>), String> {
        let quoi = crate::activite::quoi(op, &v);
        let r = self.ecouter(op, v, commence, dire);
        crate::activite::noter(&self.serveur, op, quoi, matches!(r, Ok((0, _))), None);
        r
    }

    fn ecouter(&self, op: &str, v: Value, commence: impl FnOnce(u64), mut dire: impl FnMut(&Value)) -> Result<(i32, Option<String>), String> {
        let (id, rx) = self.envoyer(op, v)?;
        commence(id);
        while let Ok(r) = rx.recv() {
            if ["sortie", "terminal", "secret"].iter().any(|k| r.get(k).is_some()) {
                dire(&r);
            } else if let Some(e) = r["erreur"].as_str() {
                return Err(e.into());
            } else {
                return Ok((r["fin"].as_i64().unwrap_or(0) as i32, r["dossier"].as_str().map(String::from)));
            }
        }
        Err(self.pourquoi())
    }
}

/// Les connexions ouvertes, une par serveur.
#[derive(Default)]
pub struct Liens(Mutex<HashMap<String, Arc<Mutex<Option<Arc<Lien>>>>>>);

impl Liens {
    /// La connexion à ce serveur, ouverte s'il le faut. Deux demandes en même
    /// temps n'en ouvrent qu'une ; un serveur éteint ne fait pas attendre les
    /// autres.
    pub fn vers(&self, id: &str) -> Result<Arc<Lien>, String> {
        let place = self.0.lock().unwrap_or_else(|e| e.into_inner()).entry(id.into()).or_default().clone();
        let mut p = place.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = p.as_ref().filter(|l| l.vivant()) {
            return Ok(l.clone());
        }
        let l = Lien::ouvrir(&trouver(id)?)?;
        *p = Some(l.clone());
        Ok(l)
    }

    pub fn fermer(&self, id: &str) {
        let place = self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
        if let Some(l) = place.and_then(|p| p.lock().unwrap_or_else(|e| e.into_inner()).take()) {
            l.fermer();
        }
    }

    pub fn fermer_tout(&self) {
        let ids: Vec<String> = self.0.lock().unwrap_or_else(|e| e.into_inner()).keys().cloned().collect();
        ids.iter().for_each(|i| self.fermer(i));
    }
}

// ---- Les fichiers -------------------------------------------------------------------

/// Copie en disant où on en est (0..1).
fn copier(de: &mut dyn Read, vers: &mut dyn Write, total: u64, avance: &mut dyn FnMut(f64)) -> std::io::Result<u64> {
    let (mut tampon, mut fait) = (vec![0u8; 64 * 1024], 0u64);
    while fait < total {
        let voulu = tampon.len().min((total - fait) as usize);
        let n = de.read(&mut tampon[..voulu])?;
        if n == 0 {
            break;
        }
        vers.write_all(&tampon[..n])?;
        fait += n as u64;
        avance(fait as f64 / total as f64);
    }
    Ok(fait)
}

/// Ce PC → le stockage du serveur. Le chemin voyage en hexadécimal : ni le
/// shell de Linux ni celui de Windows n'ont rien à y interpréter.
pub fn deposer(s: &Serveur, fichier: &Path, distant: &str, commun: bool, avance: &mut dyn FnMut(f64)) -> Result<(), String> {
    let r = verser(s, fichier, distant, commun, avance);
    crate::activite::noter(s, "envoyer", Some(distant.into()), r.is_ok(), None);
    r
}

fn verser(s: &Serveur, fichier: &Path, distant: &str, commun: bool, avance: &mut dyn FnMut(f64)) -> Result<(), String> {
    let mut f = std::fs::File::open(fichier).map_err(|e| e.to_string())?;
    let taille = f.metadata().map_err(|e| e.to_string())?.len();
    let mut e = ssh(s, &["-T"]).arg(commande(s, &format!("recevoir {} {taille}{}", hexa(distant.as_bytes()), if commun { " commun" } else { "" }))).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let mut entree = e.stdin.take().ok_or("ssh")?;
    let copie = copier(&mut f, &mut entree, taille, avance);
    drop(entree);
    let o = e.wait_with_output().map_err(|e| e.to_string())?;
    if o.status.success() && copie.is_ok_and(|n| n == taille) {
        return Ok(());
    }
    Err(expliquer(s, &String::from_utf8_lossy(&o.stderr)))
}

/// Le stockage du serveur → ce PC. N'écrase rien : « photo (2).jpg ».
pub fn prendre(s: &Serveur, distant: &str, dossier: &Path, commun: bool, avance: &mut dyn FnMut(f64)) -> Result<PathBuf, String> {
    let r = puiser(s, distant, dossier, commun, avance);
    crate::activite::noter(s, "prendre", Some(distant.into()), r.is_ok(), None);
    r
}

fn puiser(s: &Serveur, distant: &str, dossier: &Path, commun: bool, avance: &mut dyn FnMut(f64)) -> Result<PathBuf, String> {
    let nom = distant.rsplit('/').next().unwrap_or("").replace(['\\', ':', '\0'], "_");
    if nom.is_empty() || nom == ".." || nom == "." {
        return Err("Ce nom de fichier est refusé.".into());
    }
    let mut e = ssh(s, &["-T"]).arg(commande(s, &format!("donner {}{}", hexa(distant.as_bytes()), if commun { " commun" } else { "" }))).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let mut sortie = BufReader::new(e.stdout.take().ok_or("ssh")?);
    let mut l = String::new();
    sortie.read_line(&mut l).map_err(|e| e.to_string())?;
    let Ok(taille) = l.trim().parse::<u64>() else {
        let o = e.wait_with_output().map_err(|e| e.to_string())?;
        return Err(expliquer(s, &String::from_utf8_lossy(&o.stderr)));
    };
    std::fs::create_dir_all(dossier).map_err(|e| e.to_string())?;
    let (base, ext) = match nom.rsplit_once('.') {
        Some((b, x)) if !b.is_empty() => (b.to_string(), format!(".{x}")),
        _ => (nom.clone(), String::new()),
    };
    let mut n = 1;
    let (chemin, mut f) = loop {
        let c = dossier.join(if n == 1 { nom.clone() } else { format!("{base} ({n}){ext}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&c) {
            Ok(f) => break (c, f),
            Err(x) if x.kind() == std::io::ErrorKind::AlreadyExists && n < 1000 => n += 1,
            Err(x) => return Err(x.to_string()),
        }
    };
    let copie = copier(&mut sortie, &mut f, taille, avance);
    let _ = e.wait();
    if copie.is_ok_and(|n| n == taille) {
        return Ok(chemin);
    }
    let _ = std::fs::remove_file(&chemin);
    Err(t("The transfer was cut off.", "Le transfert s'est coupé.").into())
}

/// La box a donné une autre adresse au serveur : on le cherche sur le réseau,
/// et c'est sa clé qui dit que c'est bien lui.
pub fn retrouver(id: &str) -> Result<Serveur, String> {
    let s = trouver(id)?;
    let mut ports = vec![s.port];
    s.voies.iter().for_each(|v| if !ports.contains(&v.1) { ports.push(v.1) });
    // Notre réseau, puis celui de la box quand on est dans un mesh.
    for tour in 0..2 {
        let adresses = if tour == 0 { crate::appairage::candidats() } else { crate::appairage::candidats_amont() };
        for port in &ports {
            for a in crate::appairage::ports_ouverts(adresses.clone(), *port) {
                let essai = Serveur { adresse: a.to_string(), port: *port, ..s.clone() };
                if ssh(&essai, &["-T"]).arg(commande(&s, "version")).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|x| x.success()) {
                    return modifier(id, None, Some(&essai.adresse), Some(*port));
                }
            }
        }
    }
    Err(t("It isn't on your network right now. Is it switched on?", "Il n'est pas sur ton réseau en ce moment. Est-il allumé ?").into())
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn un_windows_en_powershell_lance_aussi_notre_programme() {
        let mut s: Serveur = serde_json::from_str(r#"{"id":"s1","nom":"pc","adresse":"192.168.1.20","port":22,"utilisateur":"lea","cle_hote":"","commande":"\"C:\\Program Files\\grenOS Serveur\\grenserveur.exe\"","systeme":"windows"}"#).unwrap();
        assert_eq!(commande(&s, "api"), r#"cmd /c "C:\Program Files\grenOS Serveur\grenserveur.exe" api"#);
        (s.commande, s.systeme) = ("grenserveur".into(), "linux".into());
        assert_eq!(commande(&s, "api"), "grenserveur api");
    }

    #[test]
    fn ce_que_ssh_a_dit() {
        let s: Serveur = serde_json::from_str(r#"{"id":"s1","nom":"nas","adresse":"192.168.1.20","port":22,"utilisateur":"root","cle_hote":"","commande":"grenserveur","systeme":"linux"}"#).unwrap();
        let ouverte = "@ WARNING: UNPROTECTED PRIVATE KEY FILE! @\nPermissions for 'cle' are too open.\nroot@192.168.1.20: Permission denied (publickey).";
        assert!(cle_ouverte(ouverte) && expliquer(&s, ouverte) != cle_refusee());
        assert_eq!(expliquer(&s, "root@192.168.1.20: Permission denied (publickey)."), cle_refusee());
        assert_eq!(expliquer(&s, "Au caractere Ligne:1\nUnexpectedToken\n \n"), "UnexpectedToken");
    }

    #[test]
    fn le_chemin_habituel_n_attend_pas_les_autres() {
        let (ici, la) = (std::net::TcpListener::bind("127.0.0.1:0").unwrap(), std::net::TcpListener::bind("127.0.0.1:0").unwrap());
        let voie = |l: &std::net::TcpListener| ("127.0.0.1".to_string(), l.local_addr().unwrap().port());
        // 192.0.2.1 n'existe nulle part : elle ne répond jamais.
        let muette = ("192.0.2.1".to_string(), 22);
        let debut = std::time::Instant::now();
        assert_eq!(repondent(&[voie(&ici), voie(&la), muette.clone()]).next(), Some(voie(&ici)));
        assert_eq!(repondent(&[muette, voie(&la)]).next(), Some(voie(&la)));
        assert!(debut.elapsed() < Duration::from_millis(1500));
    }

    #[test]
    fn les_chemins() {
        let v = |x: &[(&str, u16)]| x.iter().map(|(a, p)| (a.to_string(), *p)).collect::<Vec<_>>();
        // Le mesh n'a pas su dire son adresse : celle qui a marché reste.
        let connues = v(&[("192.168.1.50", 47822), ("192.168.68.20", 47822)]);
        assert_eq!(completer(&connues, v(&[("192.168.68.21", 47822), ("", 47822)])), v(&[("192.168.68.21", 47822), ("192.168.1.50", 47822)]));
        assert_eq!(completer(&[], v(&[("", 47822), ("-oProxyCommand=x", 1), ("10.0.0.2", 22)])), v(&[("10.0.0.2", 22)]));
        // Une liste d'avant la 0.2 se lit toujours.
        let s: Serveur = serde_json::from_str(r#"{"id":"s1","nom":"nas","adresse":"192.168.1.20","port":22,"utilisateur":"root","cle_hote":"","commande":"grenserveur","systeme":"linux"}"#).unwrap();
        assert!(s.voies.is_empty());
    }

    #[test]
    fn garder_renommer_retirer() {
        let d = std::env::temp_dir().join(format!("grenserveurs-{}", std::process::id()));
        std::env::set_var("GRENSERVEURS_DOSSIER", &d);
        let tr = |x: char, nom: &str| Trouve {
            adresse: "192.168.1.20".into(), nom: nom.into(), port: 22, utilisateur: "root".into(), commande: "grenserveur".into(), systeme: "linux".into(), voies: Vec::new(),
            cle_hote: format!("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI{}", x.to_string().repeat(43)),
        };
        let a = garder(tr('A', "salon")).unwrap();
        let b = garder(tr('B', "Salon")).unwrap();
        assert_eq!(b.nom, "Salon-2");
        assert_eq!(garder(tr('A', "salon")).unwrap().id, a.id);
        assert_eq!(liste().len(), 2);
        assert!(modifier(&b.id, Some("SALON"), None, None).is_err());
        assert!(modifier(&b.id, None, Some("-oProxyCommand=x"), None).is_err());
        assert!(garder(Trouve { utilisateur: "-oX".into(), ..tr('C', "x") }).is_err());
        assert!(lire(d.join("connus")).contains(&format!("{} ssh-ed25519", a.id)));
        let args = arguments(&a, &["-T"]);
        let i = args.iter().position(|x| x == "--").unwrap();
        assert_eq!(args[i + 1], "192.168.1.20");
        retirer(&a.id).unwrap();
        assert_eq!(liste().len(), 1);
        let _ = std::fs::remove_dir_all(d);
    }
}
