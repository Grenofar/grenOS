//! `grenserveur api` : ce que le serveur répond au PC qui le gère.
//!
//! Lancé par SSH, il vit le temps de la connexion. Une ligne JSON par
//! message : {"id": 7, "op": "services"} donne {"id": 7, "ok": …} ou
//! {"id": 7, "erreur": "…"}. Une commande donne d'abord des {"id": 7,
//! "sortie": "…"}, puis {"id": 7, "fin": code}.
//!
//! Une seule connexion par serveur : rien à rouvrir à chaque rafraîchissement,
//! et le même protocole vers Linux et vers Windows.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Au-delà, une commande qui déverse sans fin (`yes`) est arrêtée.
const SORTIE_MAX: usize = 8 * 1024 * 1024;
/// Sépare la sortie d'une commande du dossier où elle s'est terminée.
const MARQUE: char = '\u{1e}';

struct Enfant {
    pid: u32,
    entree: Option<ChildStdin>,
}

#[derive(Clone, Default)]
struct Seance {
    ecran: Arc<Mutex<()>>,
    enfants: Arc<Mutex<HashMap<u64, Enfant>>>,
    /// Les apt en route : on ne les coupe pas si la connexion tombe.
    proteges: Arc<AtomicUsize>,
}

impl Seance {
    fn dire(&self, v: Value) {
        let _g = self.ecran.lock().unwrap_or_else(|e| e.into_inner());
        let mut o = std::io::stdout().lock();
        // Le PC est parti : on n'écrit plus, mais un apt finit son travail.
        let _ = o.write_all(format!("{v}\n").as_bytes()).and_then(|_| o.flush());
    }

    fn arreter(&self, id: u64) {
        let pid = self.enfants.lock().unwrap_or_else(|e| e.into_inner()).get(&id).map(|e| e.pid);
        if let Some(pid) = pid {
            tuer(pid);
        }
    }

    /// Lance, transmet la sortie au fil de l'eau, rend (code, dossier final).
    fn courir(&self, id: u64, mut k: Command, garder_entree: bool) -> Result<(i32, Option<String>), String> {
        k.stdin(if garder_entree { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut k, 0);
        let mut e = k.spawn().map_err(|e| e.to_string())?;
        let (sortie, erreurs) = (e.stdout.take(), e.stderr.take());
        self.enfants.lock().unwrap_or_else(|e| e.into_inner()).insert(id, Enfant { pid: e.id(), entree: e.stdin.take() });
        let total = Arc::new(AtomicUsize::new(0));
        let (s2, t2, pid) = (self.clone(), total.clone(), e.id());
        let fil = std::thread::spawn(move || {
            if let Some(x) = erreurs {
                s2.transmettre(id, x, &t2, pid);
            }
        });
        let dossier = sortie.and_then(|x| self.transmettre(id, x, &total, pid));
        let _ = fil.join();
        let code = e.wait().map(|s| s.code().unwrap_or(130)).unwrap_or(1);
        self.enfants.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
        Ok((code, dossier))
    }

    fn transmettre(&self, id: u64, mut source: impl Read, total: &AtomicUsize, pid: u32) -> Option<String> {
        let (mut tampon, mut reste, mut dossier) = ([0u8; 8192], Vec::new(), None::<String>);
        loop {
            let n = source.read(&mut tampon).unwrap_or(0);
            reste.extend_from_slice(&tampon[..n]);
            // Un accent coupé en deux attend sa suite.
            let garde = if n == 0 { 0 } else { incomplet(&reste) };
            let mut texte = String::from_utf8_lossy(&reste[..reste.len() - garde]).into_owned();
            reste.drain(..reste.len() - garde);
            if let Some(d) = &mut dossier {
                d.push_str(&texte);
                texte.clear();
            } else if let Some(i) = texte.find(MARQUE) {
                dossier = Some(texte[i..].to_string());
                texte.truncate(i);
            }
            if !texte.is_empty() {
                let t = total.fetch_add(texte.len(), Ordering::SeqCst) + texte.len();
                self.dire(json!({"id": id, "sortie": texte}));
                if t > SORTIE_MAX {
                    self.dire(json!({"id": id, "sortie": "\n[grenOS : trop de texte, commande arrêtée]\n"}));
                    tuer(pid);
                    break;
                }
            }
            if n == 0 {
                break;
            }
        }
        dossier.map(|d| d.trim_matches(|c: char| c == MARQUE || c.is_whitespace()).to_string()).filter(|d| !d.is_empty())
    }

    fn traiter(&self, id: u64, d: &Value) -> Result<Value, String> {
        let t = |k: &str| d[k].as_str().unwrap_or("");
        match t("op") {
            "etat" => Ok(crate::etat::etat()),
            "services" => crate::services::liste(),
            "service" => crate::services::agir(t("nom"), t("action")),
            "journal" => crate::services::journal(t("nom")),
            "applis" => crate::applis::liste(),
            "chercher" => {
                let la = crate::applis::installes();
                Ok(json!(crate::applis::chercher(t("mot")).iter().map(|(n, x)| json!({"slug": n, "nom": n, "description": x, "installe": la.contains(n)})).collect::<Vec<_>>()))
            }
            // Les mêmes gestes, sur le stockage commun à plusieurs serveurs.
            "stockage" if d["commun"] == true => crate::s3::liste(t("chemin")),
            "creer" if d["commun"] == true => crate::s3::creer(t("chemin")),
            "effacer" if d["commun"] == true => crate::s3::effacer(t("chemin")),
            "renommer" if d["commun"] == true => crate::s3::renommer(t("de"), t("vers")),
            "stockage" => crate::stockage::liste(t("chemin")),
            "creer" => crate::stockage::creer(t("chemin")),
            "effacer" => crate::stockage::effacer(t("chemin")),
            "renommer" => crate::stockage::renommer(t("de"), t("vers")),
            "commun" => crate::garage::traiter(d),
            "commun_installer" => {
                let mut k = Command::new("bash");
                k.args(["-c", &crate::garage::script_installer()]);
                self.proteges.fetch_add(1, Ordering::SeqCst);
                let r = self.courir(id, k, false);
                self.proteges.fetch_sub(1, Ordering::SeqCst);
                Ok(json!({"fin": r?.0}))
            }
            "appli" => {
                let paquets = if t("nom").is_empty() { Vec::new() } else { crate::applis::paquets_de(t("nom")).ok_or("Cette application est introuvable.")?.1 };
                let script = crate::applis::script(t("action"), &paquets)?;
                let mut k = Command::new("bash");
                k.args(["-c", &script]);
                self.proteges.fetch_add(1, Ordering::SeqCst);
                let r = self.courir(id, k, false);
                self.proteges.fetch_sub(1, Ordering::SeqCst);
                Ok(json!({"fin": r?.0}))
            }
            "commande" => {
                let (code, dossier) = self.courir(id, commande(t("texte"), t("dossier")), true)?;
                Ok(json!({"fin": code, "dossier": dossier}))
            }
            "alimentation" => {
                if crate::commun::conteneur() {
                    return Err("Un conteneur s'arrête et redémarre depuis Docker.".into());
                }
                let bien = match (t("action"), cfg!(windows)) {
                    ("redemarrer", false) => crate::commun::reussit("systemctl", &["--no-block", "reboot"]),
                    ("eteindre", false) => crate::commun::reussit("systemctl", &["--no-block", "poweroff"]),
                    ("redemarrer", true) => crate::commun::reussit("shutdown", &["/r", "/t", "3"]),
                    ("eteindre", true) => crate::commun::reussit("shutdown", &["/s", "/t", "3"]),
                    _ => return Err("action inconnue".into()),
                };
                if bien { Ok(json!(true)) } else { Err("La machine a refusé.".into()) }
            }
            _ => Err("Ce serveur ne connaît pas cette demande : mets-le à jour.".into()),
        }
    }
}

/// Combien d'octets, à la fin, commencent un caractère qui n'est pas fini ?
fn incomplet(o: &[u8]) -> usize {
    for i in 1..=o.len().min(3) {
        let b = o[o.len() - i];
        if b & 0xC0 == 0x80 {
            continue;
        }
        let voulu = if b >= 0xF0 { 4 } else if b >= 0xE0 { 3 } else if b >= 0xC0 { 2 } else { 1 };
        return if voulu > i { i } else { 0 };
    }
    0
}

#[cfg(unix)]
fn tuer(pid: u32) {
    // SAFETY: le groupe de NOTRE enfant (process_group(0)), jamais un autre.
    unsafe { libc::kill(-(pid as i32), libc::SIGTERM) };
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        // SAFETY: idem ; s'il est déjà fini, kill ne trouve personne.
        unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
    });
}

#[cfg(windows)]
fn tuer(pid: u32) {
    crate::commun::reussit("taskkill", &["/T", "/F", "/PID", &pid.to_string()]);
}

/// La commande de la personne, dans le dossier où elle en était. À la fin, la
/// sortie dit où elle est arrivée : `cd` marche donc d'une commande à l'autre.
fn commande(texte: &str, dossier: &str) -> Command {
    if cfg!(windows) {
        let d = dossier.replace('\'', "''");
        let aller = if d.is_empty() { "Set-Location ~".to_string() } else { format!("Set-Location -LiteralPath '{d}'") };
        let mut k = crate::commun::programme("powershell.exe");
        k.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command",
            &format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8;$ProgressPreference='SilentlyContinue';{aller};\n{texte}\n;$grenc=if($?){{0}}else{{1}};if($LASTEXITCODE){{$grenc=$LASTEXITCODE}};[Console]::Out.Write([char]30+(Get-Location).Path+[char]30);exit $grenc")]);
        return k;
    }
    let mut k = Command::new("bash");
    k.args(["-c", "cd -- \"${1:-$HOME}\" 2>/dev/null || cd /; eval \"$2\"; c=$?; printf '\\036%s\\036' \"$PWD\"; exit $c", "grenserveur", dossier, texte]);
    k.env("TERM", "dumb").env("PAGER", "cat").env("SYSTEMD_PAGER", "cat").env("DEBIAN_FRONTEND", "noninteractive");
    k
}

pub fn servir() -> i32 {
    let s = Seance::default();
    s.dire(json!({"id": 0, "ok": {"version": crate::VERSION}}));
    for l in std::io::stdin().lock().lines() {
        let Ok(l) = l else { break };
        let Ok(d) = serde_json::from_str::<Value>(&l) else { continue };
        let id = d["id"].as_u64().unwrap_or(0);
        // Ces deux-là s'adressent à une commande en route : tout de suite.
        match d["op"].as_str() {
            Some("arreter") => {
                s.arreter(d["cible"].as_u64().unwrap_or(0));
                continue;
            }
            Some("entree") => {
                if let Some(e) = s.enfants.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&d["cible"].as_u64().unwrap_or(0)).and_then(|e| e.entree.as_mut()) {
                    let _ = e.write_all(d["texte"].as_str().unwrap_or("").as_bytes()).and_then(|_| e.flush());
                }
                continue;
            }
            _ => {}
        }
        let s = s.clone();
        std::thread::spawn(move || {
            let r = s.traiter(id, &d);
            s.dire(match r {
                Ok(v) if v.get("fin").is_some() => {
                    let mut v = v;
                    v["id"] = json!(id);
                    v
                }
                Ok(v) => json!({"id": id, "ok": v}),
                Err(e) => json!({"id": id, "erreur": e}),
            });
        });
    }
    // Le PC est parti. Les commandes s'arrêtent, comme quand on ferme un
    // terminal ; une installation, elle, va au bout : coupée au milieu, dpkg
    // resterait à réparer.
    while s.proteges.load(Ordering::SeqCst) > 0 {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let restants: Vec<u32> = s.enfants.lock().unwrap_or_else(|e| e.into_inner()).values().map(|e| e.pid).collect();
    if !restants.is_empty() {
        restants.into_iter().for_each(tuer);
        std::thread::sleep(std::time::Duration::from_millis(3300));
    }
    0
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn les_accents_coupes() {
        let e = "é€😀".as_bytes();
        assert_eq!((incomplet(&e[..1]), incomplet(&e[..2]), incomplet(&e[..4]), incomplet(&e[..8]), incomplet(e)), (1, 0, 2, 3, 0));
        assert_eq!(incomplet(b"abc"), 0);
    }

    #[cfg(unix)]
    #[test]
    fn une_commande_garde_son_dossier() {
        let s = Seance::default();
        let (code, d) = s.courir(1, commande("cd /usr && false", "/etc"), true).unwrap();
        assert_eq!((code, d.as_deref()), (1, Some("/usr")));
        let (code, d) = s.courir(2, commande("pwd", "/n'existe pas"), true).unwrap();
        assert_eq!((code, d.as_deref()), (0, Some("/")));
        let (code, _) = s.courir(3, commande("exit 7", ""), true).unwrap();
        assert_eq!(code, 7);
    }
}
