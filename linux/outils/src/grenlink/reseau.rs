//! Le réseau du PC : son adresse, l'adresse matérielle de sa carte (pour le
//! réveil) et le réglage Wake-on-LAN de NetworkManager.
//!
//! RÉVEILLER UN PC QUI DORT. En veille, la carte réseau reste alimentée et
//! guette un « paquet magique » : 6 fois 0xFF puis 16 fois son adresse
//! matérielle. NetworkManager sait le lui demander (802-3-ethernet.wake-on-lan
//! = magic, ou 802-11-wireless.wake-on-wlan pour le Wi-Fi), et le pose à
//! chaque connexion. Le compte de la session a ce droit sans mot de passe
//! (settings.modify.system, allow_active). En Ethernet ça marche presque
//! toujours ; en Wi-Fi, seulement si la carte et son pilote le permettent.

use std::fs;
use std::net::UdpSocket;
use std::process::Command;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Interface {
    pub nom: String,
    pub mac: String,
    pub wifi: bool,
}

/// L'interface de la route par défaut (/proc/net/route).
pub fn interface() -> Option<Interface> {
    let table = fs::read_to_string("/proc/net/route").ok()?;
    let nom = route_par_defaut(&table)?;
    let mac = fs::read_to_string(format!("/sys/class/net/{nom}/address")).unwrap_or_default().trim().to_string();
    let wifi = std::path::Path::new(&format!("/sys/class/net/{nom}/wireless")).exists();
    Some(Interface { nom, mac, wifi })
}

pub fn route_par_defaut(table: &str) -> Option<String> {
    table
        .lines()
        .skip(1)
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|c| c.len() > 7 && c[1] == "00000000" && c[7] == "00000000")
        .map(|c| c[0].to_string())
        .next()
}

/// L'adresse IPv4 par laquelle le PC sort (aucun paquet n'est envoyé).
pub fn adresse() -> Option<String> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

/// Le nom de la machine, pour se présenter.
pub fn nom_machine() -> String {
    let n = fs::read_to_string("/etc/hostname").unwrap_or_default().trim().to_string();
    if n.is_empty() { "grenOS".into() } else { n }
}

fn nmcli(args: &[&str]) -> Result<String, String> {
    let sortie = Command::new("nmcli").args(args).output().map_err(|e| format!("nmcli : {e}"))?;
    if sortie.status.success() {
        Ok(String::from_utf8_lossy(&sortie.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&sortie.stderr).trim().to_string())
    }
}

fn propriete(i: &Interface) -> &'static str {
    if i.wifi { "802-11-wireless.wake-on-wlan" } else { "802-3-ethernet.wake-on-lan" }
}

fn connexion(i: &Interface) -> Result<String, String> {
    let uuid = nmcli(&["-g", "GENERAL.CON-UUID", "device", "show", &i.nom])?;
    if uuid.is_empty() { Err(format!("{} n'a pas de connexion NetworkManager", i.nom)) } else { Ok(uuid) }
}

/// Le réglage tel que NetworkManager le tient : vrai si « magic » est posé.
pub fn reveil_pose(i: &Interface) -> bool {
    connexion(i)
        .and_then(|uuid| nmcli(&["-g", propriete(i), "connection", "show", &uuid]))
        .map(|v| v.split(',').any(|m| m.trim() == "magic"))
        .unwrap_or(false)
}

/// Pose ou retire le réveil par paquet magique, puis le réapplique sans
/// couper la connexion.
pub fn regler_reveil(i: &Interface, actif: bool) -> Result<(), String> {
    let uuid = connexion(i)?;
    let valeur = if actif { "magic" } else { "default" };
    nmcli(&["connection", "modify", &uuid, propriete(i), valeur])?;
    nmcli(&["device", "reapply", &i.nom])?;
    Ok(())
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn route() {
        let t = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n\
                 enp4s0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n\
                 enp4s0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n";
        assert_eq!(route_par_defaut(t).as_deref(), Some("enp4s0"));
        assert_eq!(route_par_defaut("Iface\n"), None);
    }
}
