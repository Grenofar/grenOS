//! Être un serveur : la clé de la machine, les PC autorisés, le pare-feu, et
//! l'interrupteur « ce PC est un serveur » d'un grenOS ou d'un Windows
//! ordinaire.
//!
//! Sous Linux, le SSH est dropbear (300 Ko), lancé par systemd À LA CONNEXION
//! (`grenos-ssh.socket`) : personne n'est connecté, rien ne tourne. Pas de mot
//! de passe : une clé reçue par l'appairage, ou rien.
//! Sous Windows, c'est le serveur OpenSSH de Microsoft.

use crate::appairage::{cle_publique, Moi};
use crate::commun::{dossier_serveur, lire, reussit, sortie};
use serde_json::{json, Value};
use std::path::PathBuf;

pub const SOCKET: &str = "grenos-ssh.socket";
/// Rouvre de temps en temps le passage demandé au routeur (passage.rs).
const MINUTEUR: &str = "grenos-passages.timer";

pub fn fichier_autorises() -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(std::env::var_os("ProgramData").unwrap_or_else(|| "C:\\ProgramData".into())).join("ssh").join("administrators_authorized_keys")
    } else {
        dossier_serveur().join("authorized_keys")
    }
}

/// Les PC autorisés : (clé, nom).
pub fn autorises() -> Vec<(String, String)> {
    lire(fichier_autorises()).lines().filter_map(|l| {
        let k = cle_publique(l)?;
        let nom = l.split_whitespace().nth(2)?.strip_prefix("grenserveurs:")?.to_string();
        Some((k, nom))
    }).collect()
}

/// Ajoute un PC (sa clé, vérifiée, et son nom). Le même PC deux fois ne donne
/// qu'une ligne ; les lignes des autres ne bougent pas.
pub fn autoriser(cle: &str, nom: &str) -> Result<(), String> {
    let cle = cle_publique(cle).ok_or("Cette clé n'est pas une clé ssh-ed25519.")?;
    let nom = crate::commun::nom_propre(nom).unwrap_or_else(|| "pc".into());
    let mut lignes: Vec<String> = lire(fichier_autorises()).lines().filter(|l| !l.trim().is_empty() && !l.contains(&cle)).map(String::from).collect();
    lignes.push(format!("{cle} grenserveurs:{nom}"));
    poser(&lignes)
}

/// Retire un PC par son nom, ou tous.
pub fn oublier(nom: Option<&str>) -> Result<usize, String> {
    let toutes: Vec<String> = lire(fichier_autorises()).lines().map(String::from).collect();
    let restent: Vec<String> = toutes.iter().filter(|l| !match nom {
        Some(n) => l.ends_with(&format!(" grenserveurs:{n}")),
        None => l.contains(" grenserveurs:"),
    }).cloned().collect();
    let n = toutes.len() - restent.len();
    if n > 0 {
        poser(&restent)?;
        // Celui qu'on vient d'oublier est peut-être connecté : dehors.
        raccrocher();
    }
    Ok(n)
}

/// Coupe les connexions en cours ; un PC encore autorisé se reconnecte tout
/// seul. Le serveur SSH seulement (`main`) : une mise à jour en route finit.
fn raccrocher() {
    if cfg!(unix) && std::path::Path::new("/run/systemd/system").exists() {
        reussit("systemctl", &["kill", "--kill-whom=main", "grenos-ssh@*.service"]);
    }
}

/// Le dossier des clés, à root seul en écriture : sinon dropbear écarte tout
/// ce qu'il contient. Répare aussi un dossier né avant la 0.1.2.
#[cfg(unix)]
fn serrer() {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(dossier_serveur(), std::fs::Permissions::from_mode(0o755));
}
#[cfg(windows)]
fn serrer() {}

fn poser(lignes: &[String]) -> Result<(), String> {
    let f = fichier_autorises();
    let texte = if lignes.is_empty() { String::new() } else { lignes.join("\n") + "\n" };
    // Lisible par tous : des clés PUBLIQUES, et la fenêtre montre qui gère ce PC
    // sans demander le mot de passe.
    crate::commun::ecrire(&f, &texte, false).map_err(|e| format!("{} : {e}", f.display()))?;
    serrer();
    if cfg!(windows) {
        // sshd refuse ce fichier si quelqu'un d'autre que SYSTEM et les
        // administrateurs peut y écrire. Les SID, pas les noms : « Administrateurs »
        // ne s'écrit pas pareil dans toutes les langues.
        let c = f.to_string_lossy().into_owned();
        if !reussit("icacls", &[&c, "/inheritance:r", "/grant:r", "*S-1-5-32-544:F", "/grant:r", "*S-1-5-18:F"]) {
            return Err("Windows a refusé de protéger le fichier des clés.".into());
        }
    }
    Ok(())
}

fn cle_hote() -> Result<String, String> {
    if cfg!(windows) {
        let f = PathBuf::from(std::env::var_os("ProgramData").unwrap_or_default()).join("ssh").join("ssh_host_ed25519_key.pub");
        return cle_publique(&lire(f)).ok_or("Le serveur SSH de Windows n'a pas encore de clé : active d'abord ce PC comme serveur.".into());
    }
    let f = dossier_serveur().join("cle_hote");
    let c = f.to_string_lossy().into_owned();
    if !f.exists() {
        // Fabriquée ICI, à la première demande : une clé livrée dans l'image
        // serait la même sur tous les serveurs du monde.
        std::fs::create_dir_all(dossier_serveur()).map_err(|e| e.to_string())?;
        if !reussit("dropbearkey", &["-t", "ed25519", "-f", &c]) {
            return Err("La clé du serveur n'a pas pu être créée (dropbearkey).".into());
        }
    }
    sortie("dropbearkey", &["-y", "-f", &c]).1.lines().find_map(cle_publique).ok_or("La clé du serveur est illisible.".into())
}

pub fn port_ssh() -> u16 {
    std::env::var("GRENOS_PORT_SSH").ok().and_then(|v| v.parse().ok())
        .or_else(|| lire(dossier_serveur().join("port")).trim().parse().ok())
        .or_else(|| lire("/usr/share/grenos-serveur/port").trim().parse().ok())
        .unwrap_or(22)
}

pub fn moi() -> Result<Moi, String> {
    let (utilisateur, commande) = if cfg!(windows) {
        let soi = std::env::current_exe().map_err(|e| e.to_string())?;
        (std::env::var("USERNAME").unwrap_or_default(), format!("\"{}\"", soi.display()))
    } else {
        ("root".into(), "grenserveur".into())
    };
    Ok(Moi { voies: Default::default(), cle_hote: cle_hote()?, port: port_ssh(), utilisateur, commande })
}

/// Le « lien » d'un serveur, à coller dans GrenServeurs quand le code ne
/// passe pas (serveur loué, hors du réseau).
pub fn lien() -> Result<String, String> {
    let m = moi()?;
    Ok(crate::appairage::hexa(json!({
        "nom": crate::commun::nom_machine(), "cle_hote": m.cle_hote, "port": m.port, "utilisateur": m.utilisateur, "commande": m.commande,
        "systeme": if cfg!(windows) { "windows" } else { "linux" },
    }).to_string().as_bytes()))
}

/// Un port ouvert dans le pare-feu, le temps d'un appairage. Refermé quand on
/// lâche la valeur. Sans pare-feu actif, ne fait rien.
pub struct PareFeu(Vec<Vec<String>>);

const PRIVES: [&str; 3] = ["192.168.0.0/16", "10.0.0.0/8", "172.16.0.0/12"];

fn ufw_actif() -> bool {
    lire("/etc/ufw/ufw.conf").lines().any(|l| matches!(l.trim().to_lowercase().as_str(), "enabled=yes" | "enabled=\"yes\""))
}

/// Ouvre un port pour de bon, au réseau de la maison seulement, jamais à
/// Internet. Sans pare-feu actif, ne fait rien.
pub fn ufw_ouvrir(port: u16, pourquoi: &str) {
    if ufw_actif() {
        for r in PRIVES {
            reussit("ufw", &["allow", "from", r, "to", "any", "port", &port.to_string(), "proto", "tcp", "comment", pourquoi]);
        }
    }
}

pub fn ufw_fermer(port: u16) {
    if ufw_actif() {
        for r in PRIVES {
            reussit("ufw", &["delete", "allow", "from", r, "to", "any", "port", &port.to_string(), "proto", "tcp"]);
        }
    }
}

impl PareFeu {
    pub fn ouvrir(port: u16) -> PareFeu {
        if cfg!(windows) {
            let bien = crate::commun::powershell(&format!("New-NetFirewallRule -Name grenserveur-code -DisplayName 'grenOS Serveur (code)' -Direction Inbound -Protocol TCP -LocalPort {port} -RemoteAddress LocalSubnet,192.168.0.0/16,10.0.0.0/8,172.16.0.0/12 -Action Allow | Out-Null")).0;
            return PareFeu(if bien { vec![vec!["windows".into()]] } else { Vec::new() });
        }
        if !ufw_actif() {
            return PareFeu(Vec::new());
        }
        // Dans le noyau seulement, comme temprep : un redémarrage l'efface.
        PareFeu(PRIVES.iter().filter_map(|r| {
            let regle: Vec<String> = ["-p", "tcp", "--dport", &port.to_string(), "-s", r, "-m", "comment", "--comment", "grenserveur-code", "-j", "ACCEPT"].iter().map(|s| s.to_string()).collect();
            let mut a = vec!["-I", "INPUT", "1"];
            a.extend(regle.iter().map(String::as_str));
            reussit("iptables", &a).then_some(regle)
        }).collect())
    }
}

impl Drop for PareFeu {
    fn drop(&mut self) {
        for r in &self.0 {
            if cfg!(windows) {
                crate::commun::powershell("Remove-NetFirewallRule -Name grenserveur-code");
            } else {
                let mut a = vec!["-D", "INPUT"];
                a.extend(r.iter().map(String::as_str));
                reussit("iptables", &a);
            }
        }
    }
}

/// Le premier programme d'un conteneur : le serveur SSH, et le code tant que
/// personne n'est relié. `GRENOS_CLE` autorise un PC sans code.
#[cfg(unix)]
pub fn conteneur() -> i32 {
    use std::os::unix::process::CommandExt;
    let prepare = || -> Result<(), String> {
        cle_hote()?;
        std::fs::create_dir_all(crate::stockage::racine()).map_err(|e| e.to_string())?;
        if let Ok(k) = std::env::var("GRENOS_CLE") {
            autoriser(&k, k.split_whitespace().nth(2).unwrap_or("pc"))?;
        }
        Ok(())
    };
    if let Err(e) = prepare() {
        crate::commun::non(&e);
        return 1;
    }
    if autorises().is_empty() {
        let _ = std::process::Command::new("/proc/self/exe").args(["relier", "--toujours"]).spawn();
    }
    // dropbear prend notre place : premier programme du conteneur, il ramasse
    // aussi les programmes finis. Rien d'autre ne reste en mémoire.
    let e = std::process::Command::new("dropbear").args(["-F", "-E", "-p", "22"]).args(OPTIONS_SSH).exec();
    crate::commun::non(&format!("dropbear : {e}"));
    1
}

/// Pas de mot de passe, pas de tunnel. Les mêmes que dans grenos-ssh@.service.
#[cfg(unix)]
const OPTIONS_SSH: [&str; 12] = ["-s", "-j", "-k", "-m", "-K", "30", "-T", "3", "-r", "/etc/grenos-serveur/cle_hote", "-D", "/etc/grenos-serveur"];

// ---- « Ce PC est un serveur » ----------------------------------------------------

pub fn etat() -> Value {
    let actif = if cfg!(windows) {
        crate::commun::powershell("(Get-Service sshd).Status").1.trim() == "Running"
    } else {
        reussit("systemctl", &["is-active", "--quiet", SOCKET])
    };
    json!({
        "actif": actif, "nom": crate::commun::nom_machine(), "port": port_ssh(),
        "adresses": crate::appairage::adresses_locales().iter().map(|(a, _)| a.to_string()).collect::<Vec<_>>(),
        // Sous Windows, seul un administrateur lit ce fichier (sshd l'exige) :
        // « on ne sait pas », et non « personne ».
        "pc": match std::fs::File::open(fichier_autorises()) {
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Value::Null,
            _ => json!(autorises().iter().map(|x| x.1.clone()).collect::<Vec<_>>()),
        },
        "stockage": crate::stockage::racine(),
        // Un passage est ouvert dans le routeur : il est joignable depuis la box
        // et depuis un autre mesh.
        "passage": !crate::passage::ouverts().is_empty(),
    })
}

pub fn activer() -> Result<(), String> {
    if cfg!(windows) {
        return activer_windows();
    }
    cle_hote()?;
    serrer();
    std::fs::create_dir_all(crate::stockage::racine()).map_err(|e| e.to_string())?;
    if !reussit("systemctl", &["enable", "--now", SOCKET]) {
        return Err("Le service SSH de grenOS Serveur n'a pas démarré.".into());
    }
    reussit("systemctl", &["enable", "--now", MINUTEUR]);
    ufw_ouvrir(port_ssh(), "grenOS Serveur");
    Ok(())
}

pub fn desactiver() -> Result<(), String> {
    if cfg!(windows) {
        // Le serveur SSH était là avant nous : il est à la personne, on ne fait
        // qu'oublier les PC autorisés ici.
        if !marque_ssh().exists() {
            return oublier(None).map(|_| ());
        }
        reussit("schtasks", &["/Delete", "/F", "/TN", "grenOS Serveur"]);
        crate::passage::refermer();
        let (bien, _) = crate::commun::powershell("Stop-Service sshd -Force; Set-Service sshd -StartupType Disabled");
        return if bien { Ok(()) } else { Err("Windows n'a pas arrêté le serveur SSH.".into()) };
    }
    if !reussit("systemctl", &["disable", "--now", SOCKET]) {
        return Err("Le service n'a pas pu être arrêté.".into());
    }
    reussit("systemctl", &["disable", "--now", MINUTEUR]);
    crate::passage::refermer();
    // Les PC déjà connectés sont mis dehors aussi : « désactiver » veut dire fermé.
    raccrocher();
    ufw_fermer(port_ssh());
    Ok(())
}

/// « C'est grenOS Serveur qui a ajouté OpenSSH à ce Windows. »
fn marque_ssh() -> PathBuf {
    dossier_serveur().join("ssh-ajoute")
}

/// Le serveur OpenSSH de Microsoft. S'il était déjà là, ses réglages sont
/// ceux de la personne : on n'y touche pas. Si c'est nous qui l'ajoutons, il
/// n'accepte que les clés, et seulement le réseau local.
fn activer_windows() -> Result<(), String> {
    const SCRIPT: &str = r#"
$s = Get-Service sshd -ErrorAction SilentlyContinue
# Windows Server 2025 le livre installe mais eteint, et jamais regle : c'est
# comme s'il n'etait pas la. Ses reglages naissent a son premier lancement.
$neuf = -not $s -or ("$($s.Status)" -ne 'Running' -and -not (Test-Path "$env:ProgramData\ssh\sshd_config"))
if (-not $s) {
  $c = Get-WindowsCapability -Online -Name 'OpenSSH.Server*' | Select-Object -First 1
  Add-WindowsCapability -Online -Name $c.Name | Out-Null
}
Set-Service sshd -StartupType Automatic
Start-Service sshd
if ($neuf) {
  $f = "$env:ProgramData\ssh\sshd_config"
  for ($i = 0; $i -lt 20 -and -not (Test-Path $f); $i++) { Start-Sleep -Milliseconds 500 }
  $t = Get-Content $f | Where-Object { $_ -notmatch '^\s*#?\s*(PasswordAuthentication|PubkeyAuthentication)\b' }
  Set-Content -Path $f -Encoding ascii -Value (@('PubkeyAuthentication yes', 'PasswordAuthentication no') + $t)
  Restart-Service sshd
  Get-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -ErrorAction SilentlyContinue | Remove-NetFirewallRule
  New-Item -ItemType Directory -Force "$env:ProgramData\grenserveur" | Out-Null
  Set-Content "$env:ProgramData\grenserveur\ssh-ajoute" 'grenOS Serveur'
  New-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -DisplayName 'grenOS Serveur (SSH)' -Direction Inbound -Protocol TCP -LocalPort 22 -RemoteAddress LocalSubnet -Action Allow | Out-Null
}
if (Test-Path "$env:ProgramData\grenserveur\ssh-ajoute") {
  # La maison entiere, pas seulement ce reseau : un PC derriere la box, un autre mesh.
  Set-NetFirewallRule -Name 'OpenSSH-Server-In-TCP' -RemoteAddress LocalSubnet,192.168.0.0/16,10.0.0.0/8,172.16.0.0/12
}
'ok'
"#;
    let (bien, s) = crate::commun::powershell(SCRIPT);
    if !bien || !s.contains("ok") {
        return Err("Windows n'a pas pu installer son serveur SSH. Il faut Internet et un compte administrateur.".into());
    }
    if let Ok(soi) = std::env::current_exe() {
        reussit("schtasks", &["/Create", "/F", "/RU", "SYSTEM", "/SC", "MINUTE", "/MO", "30", "/TN", "grenOS Serveur", "/TR", &format!("\"{}\" passages", soi.display())]);
    }
    std::fs::create_dir_all(crate::stockage::racine()).map_err(|e| e.to_string())?;
    cle_hote().map(|_| ())
}
