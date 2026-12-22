//! Les services : les voir, les lancer, les arrêter, lire leur journal.

use crate::commun::{reussit, sortie};
use serde_json::{json, Value};

/// Un nom de service, jamais une option.
pub fn nom_valable(n: &str) -> bool {
    let permis = if cfg!(windows) { "-_.@$ " } else { "-_.@:\\" };
    !n.is_empty() && n.len() < 200 && !n.starts_with('-') && n.chars().all(|x| x.is_ascii_alphanumeric() || permis.contains(x))
}

/// Ce qui fait marcher la machine elle-même : caché par défaut dans la fenêtre.
fn du_systeme(n: &str) -> bool {
    ["systemd-", "getty@", "serial-getty@", "user@", "user-runtime-dir@", "grenos-ssh", "kmod", "initrd-", "modprobe@", "dbus", "e2scrub", "apt-daily", "dpkg-db", "fstrim",
     "ldconfig", "rescue", "emergency", "keyboard-setup", "console-setup", "logrotate", "container-getty@", "console-getty", "quotaon", "autovt@", "networking", "dhcpcd", "grenos-", "polkit",
     "debug-shell", "apparmor", "rc-local", "plymouth", "man-db", "grub-"].iter().any(|p| n.starts_with(p))
}

#[cfg(unix)]
pub fn liste() -> Result<Value, String> {
    let (bien, unites) = sortie("systemctl", &["list-units", "--type=service", "--all", "--output=json", "--no-pager"]);
    if !bien {
        return Err("Les services ne se gèrent pas ici : ce serveur est un conteneur, il n'a qu'un seul programme.".into());
    }
    let (_, fichiers) = sortie("systemctl", &["list-unit-files", "--type=service", "--output=json", "--no-pager"]);
    Ok(fusion(&serde_json::from_str(&unites).unwrap_or_default(), &serde_json::from_str(&fichiers).unwrap_or_default()))
}

#[cfg_attr(windows, allow(dead_code))]
fn fusion(unites: &Value, fichiers: &Value) -> Value {
    let t = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
    let mut v: Vec<Value> = Vec::new();
    let mut vus = std::collections::HashSet::new();
    for u in unites.as_array().into_iter().flatten().filter(|u| u["load"] == "loaded") {
        let nom = t(u, "unit").trim_end_matches(".service").to_string();
        let demarrage = fichiers.as_array().into_iter().flatten().find(|f| t(f, "unit_file") == t(u, "unit")).map(|f| t(f, "state")).unwrap_or_default();
        let reglable = ["enabled", "disabled"].contains(&demarrage.as_str());
        vus.insert(nom.clone());
        v.push(json!({"nom": nom, "description": t(u, "description"), "actif": u["active"] == "active", "panne": u["active"] == "failed", "auto": demarrage == "enabled", "reglable": reglable, "systeme": du_systeme(&nom)}));
    }
    // Installés mais jamais lancés depuis le démarrage : systemd ne les liste
    // pas parmi les unités, et on ne pourrait pas les allumer.
    for f in fichiers.as_array().into_iter().flatten().filter(|f| f["state"] == "disabled") {
        let nom = t(f, "unit_file").trim_end_matches(".service").to_string();
        if !nom.ends_with('@') && vus.insert(nom.clone()) {
            v.push(json!({"nom": nom, "description": "", "actif": false, "panne": false, "auto": false, "reglable": true, "systeme": du_systeme(&nom)}));
        }
    }
    v.sort_by_key(|s| s["nom"].as_str().unwrap_or("").to_lowercase());
    Value::Array(v)
}

#[cfg(windows)]
pub fn liste() -> Result<Value, String> {
    let _ = du_systeme; // propre à Linux
    let (bien, s) = crate::commun::powershell("ConvertTo-Json -Compress @(Get-CimInstance Win32_Service | ForEach-Object { @{nom=$_.Name;description=$_.DisplayName;actif=($_.State -eq 'Running');auto=($_.StartMode -eq 'Auto');panne=$false;reglable=$true;systeme=($_.PathName -like '*\\Windows\\*')} })");
    if !bien {
        return Err("Windows n'a pas donné la liste des services.".into());
    }
    let mut v: Vec<Value> = serde_json::from_str(s.trim()).map_err(|e| e.to_string())?;
    v.sort_by_key(|s| s["nom"].as_str().unwrap_or("").to_lowercase());
    Ok(Value::Array(v))
}

pub fn agir(nom: &str, action: &str) -> Result<Value, String> {
    if !nom_valable(nom) {
        return Err("Ce nom de service est refusé.".into());
    }
    let bien = if cfg!(windows) {
        let n = nom.replace('\'', "''");
        let c = match action {
            "lancer" => format!("Start-Service -Name '{n}'"),
            "arreter" => format!("Stop-Service -Force -Name '{n}'"),
            "relancer" => format!("Restart-Service -Force -Name '{n}'"),
            "auto" => format!("Set-Service -Name '{n}' -StartupType Automatic"),
            "manuel" => format!("Set-Service -Name '{n}' -StartupType Manual"),
            _ => return Err("action inconnue".into()),
        };
        crate::commun::powershell(&c).0
    } else {
        let verbe = match action {
            "lancer" => "start",
            "arreter" => "stop",
            "relancer" => "restart",
            "auto" => "enable",
            "manuel" => "disable",
            _ => return Err("action inconnue".into()),
        };
        reussit("systemctl", &[verbe, "--quiet", "--", &format!("{nom}.service")])
    };
    if bien { Ok(json!(true)) } else { Err(format!("{nom} n'a pas suivi. Son journal dit pourquoi.")) }
}

pub fn journal(nom: &str) -> Result<Value, String> {
    if !nom.is_empty() && !nom_valable(nom) {
        return Err("Ce nom de service est refusé.".into());
    }
    let (_, s) = if cfg!(windows) {
        let filtre = if nom.is_empty() { String::new() } else { format!(" | Where-Object {{ $_.Message -like '*{}*' }}", nom.replace('\'', "''")) };
        crate::commun::powershell(&format!("Get-WinEvent -LogName System -MaxEvents 400{filtre} | Select-Object -First 150 | Sort-Object TimeCreated | ForEach-Object {{ \"$($_.TimeCreated.ToString('dd/MM HH:mm:ss')) $($_.Message)\" }}"))
    } else if nom.is_empty() {
        sortie("journalctl", &["-n", "200", "--no-pager", "-o", "short"])
    } else {
        sortie("journalctl", &["-n", "200", "--no-pager", "-o", "short", "-u", nom])
    };
    Ok(json!(s))
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn la_fusion() {
        let u = json!([{"unit": "nginx.service", "load": "loaded", "active": "active", "description": "Web"}, {"unit": "x.service", "load": "not-found", "active": "inactive"}]);
        let f = json!([{"unit_file": "nginx.service", "state": "enabled"}, {"unit_file": "samba.service", "state": "disabled"}, {"unit_file": "a@.service", "state": "disabled"}]);
        let v = fusion(&u, &f);
        assert_eq!(v.as_array().unwrap().len(), 2);
        assert!(v[0]["nom"] == "nginx" && v[0]["auto"] == true && v[1]["nom"] == "samba" && v[1]["actif"] == false);
    }

    #[test]
    fn les_noms_de_service() {
        assert!(nom_valable("nginx") && nom_valable("getty@tty1"));
        assert!(!nom_valable("--now") && !nom_valable("a;b") && !nom_valable("") && !nom_valable("a'b"));
    }
}
