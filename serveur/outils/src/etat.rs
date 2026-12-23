//! L'état de cette machine, en une réponse : ce que montre sa carte dans
//! GrenServeurs. Lu dans /proc et /sys ; aucun programme lancé sous Linux.

use serde_json::{json, Value};

/// Ce qui se compare entre deux instants : (processeur total, au repos,
/// octets reçus, octets envoyés).
type Compteurs = (u64, u64, u64, u64);

/// L'état de la machine, et les chemins qui y mènent : le PC qui gère garde
/// ainsi une adresse valable même quand la box les change.
pub fn etat() -> Value {
    let mut v = mesurer();
    v["voies"] = crate::passage::voies();
    v
}

fn mesurer() -> Value {
    let a = compteurs();
    std::thread::sleep(std::time::Duration::from_millis(250));
    let b = compteurs();
    let (total, repos) = (b.0.saturating_sub(a.0), b.1.saturating_sub(a.1));
    let mut v = machine();
    v["cpu"] = json!(if total == 0 { 0.0 } else { (total.saturating_sub(repos)) as f64 / total as f64 });
    v["recu"] = json!(b.2.saturating_sub(a.2) * 4);
    v["envoye"] = json!(b.3.saturating_sub(a.3) * 4);
    v["nom"] = json!(crate::commun::nom_machine());
    v["version"] = json!(crate::VERSION);
    v["os_serveur"] = json!(crate::commun::est_os_serveur());
    v["conteneur"] = json!(crate::commun::conteneur());
    v["adresses"] = json!(crate::appairage::adresses_locales().iter().map(|(a, _)| a.to_string()).collect::<Vec<_>>());
    v["stockage"] = json!(crate::stockage::racine());
    v
}

#[cfg(unix)]
mod ici {
    use super::*;
    use crate::commun::lire;
    use std::collections::HashSet;

    pub fn compteurs() -> Compteurs {
        let stat = lire("/proc/stat");
        let v: Vec<u64> = stat.lines().next().unwrap_or("").split_whitespace().skip(1).take(8).filter_map(|x| x.parse().ok()).collect();
        let (total, repos) = (v.iter().sum(), v.get(3).unwrap_or(&0) + v.get(4).unwrap_or(&0));
        let (mut recu, mut envoye) = (0, 0);
        for l in lire("/proc/net/dev").lines() {
            let Some((nom, r)) = l.split_once(':') else { continue };
            // Les ponts de Docker recomptent ce que la vraie carte a déjà vu.
            if ["lo", "docker", "veth", "br-"].iter().any(|p| nom.trim().starts_with(p)) {
                continue;
            }
            let n: Vec<u64> = r.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            recu += n.first().unwrap_or(&0);
            envoye += n.get(8).unwrap_or(&0);
        }
        (total, repos, recu, envoye)
    }

    pub fn memoire() -> (u64, u64, u64, u64) {
        let texte = lire("/proc/meminfo");
        let ko = |cle: &str| texte.lines().find_map(|l| l.strip_prefix(cle)?.strip_prefix(':')).and_then(|r| r.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) * 1024;
        let (total, dispo) = (ko("MemTotal"), ko("MemAvailable"));
        // Dans un conteneur limité, la vraie limite est la sienne.
        if let (Ok(max), Ok(pris)) = (lire("/sys/fs/cgroup/memory.max").trim().parse::<u64>(), lire("/sys/fs/cgroup/memory.current").trim().parse::<u64>()) {
            if max < total {
                return (max, pris.min(max), 0, 0);
            }
        }
        (total, total.saturating_sub(dispo), ko("SwapTotal"), ko("SwapTotal").saturating_sub(ko("SwapFree")))
    }

    fn place(point: &str) -> Option<(u64, u64)> {
        let c = std::ffi::CString::new(point).ok()?;
        // SAFETY: statvfs n'écrit que dans `v`.
        unsafe {
            let mut v: libc::statvfs = std::mem::zeroed();
            (libc::statvfs(c.as_ptr(), &mut v) == 0 && v.f_blocks > 0)
                .then(|| (v.f_blocks as u64 * v.f_frsize as u64, (v.f_blocks - v.f_bfree) as u64 * v.f_frsize as u64))
        }
    }

    pub fn disques() -> Vec<(String, u64, u64)> {
        let mut vus = HashSet::new();
        let mut v = Vec::new();
        for l in lire("/proc/mounts").lines() {
            let m: Vec<&str> = l.split(' ').collect();
            if m.len() < 3 {
                continue;
            }
            let point = m[1].replace("\\040", " ");
            let vrai = m[0].starts_with("/dev/") && !["squashfs", "iso9660", "vfat"].contains(&m[2]) && !m[0].starts_with("/dev/loop");
            // Un conteneur monte /etc/hosts et compagnie depuis le disque de l'hôte.
            let fichier = std::path::Path::new(&point).is_file();
            if (vrai && !fichier && vus.insert(m[0].to_string())) || (point == "/" && !vrai) {
                if let Some((t, u)) = place(&point) {
                    v.push((point, t, u));
                }
            }
        }
        v.sort_by_key(|d| (d.0 != "/", d.0.clone()));
        v.dedup_by(|a, b| a.0 == b.0);
        v
    }

    fn temperature() -> Option<f64> {
        std::fs::read_dir("/sys/class/thermal").ok()?.flatten()
            .filter_map(|e| lire(e.path().join("temp")).trim().parse::<f64>().ok())
            .map(|t| t / 1000.0).filter(|t| (1.0..130.0).contains(t)).reduce(f64::max)
    }

    pub fn gourmands(n: usize) -> Vec<(String, u64)> {
        let page = 4096;
        let mut v: Vec<(String, u64)> = std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| {
            let pid = e.file_name().into_string().ok().filter(|p| p.bytes().all(|b| b.is_ascii_digit()))?;
            // statm : résidentes moins partagées, ce que ce programme coûte à lui seul.
            let m: Vec<u64> = lire(format!("/proc/{pid}/statm")).split_whitespace().filter_map(|x| x.parse().ok()).collect();
            let seul = m.get(1)?.saturating_sub(*m.get(2)?) * page;
            (seul > 0).then(|| (lire(format!("/proc/{pid}/comm")).trim().to_string(), seul))
        }).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        v.truncate(n);
        v
    }

    pub fn nom_os() -> String {
        lire("/etc/os-release").lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map(|v| v.trim_matches('"').to_string()).unwrap_or_else(|| "Linux".into())
    }

    pub fn noyau() -> String {
        lire("/proc/sys/kernel/osrelease").trim().into()
    }

    pub fn allume() -> u64 {
        lire("/proc/uptime").split('.').next().and_then(|v| v.parse().ok()).unwrap_or(0)
    }

    pub fn processeur() -> (String, usize) {
        let modele = lire("/proc/cpuinfo").lines().find(|l| l.starts_with("model name") || l.starts_with("Model")).and_then(|l| l.split_once(':')).map(|(_, m)| m.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        (modele, std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1))
    }

    /// Le noyau installé le plus récent n'est pas celui qui tourne : il faut
    /// redémarrer pour que la mise à jour serve.
    pub fn redemarrer() -> bool {
        if crate::commun::conteneur() {
            return false;
        }
        let actuel = noyau();
        let mut noyaux: Vec<(std::time::SystemTime, String)> = std::fs::read_dir("/boot").into_iter().flatten().flatten().filter_map(|e| {
            let n = e.file_name().into_string().ok()?.strip_prefix("vmlinuz-")?.to_string();
            Some((e.metadata().ok()?.modified().ok()?, n))
        }).collect();
        noyaux.sort();
        noyaux.last().is_some_and(|(_, n)| *n != actuel)
    }

    pub fn machine() -> Value {
        let (mt, mu, et, eu) = memoire();
        let (modele, coeurs) = processeur();
        let charge: Vec<f64> = lire("/proc/loadavg").split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
        let maj = lire("/var/lib/grenos-serveur/maj");
        json!({
            "genre": "linux", "systeme": nom_os(), "noyau": noyau(), "allume": allume(), "processeur": modele, "coeurs": coeurs,
            "charge": charge, "memoire": [mu, mt], "echange": [eu, et],
            "disques": disques().iter().map(|(p, t, u)| json!({"point": p, "total": t, "utilise": u})).collect::<Vec<_>>(),
            "temperature": temperature(), "gourmands": gourmands(5),
            "maj": maj.trim().parse::<u32>().ok(), "redemarrer": redemarrer(),
        })
    }
}

#[cfg(windows)]
mod ici {
    use super::*;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
    use windows_sys::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::GetSystemTimes;

    pub fn compteurs() -> Compteurs {
        let u = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        // SAFETY: GetSystemTimes n'écrit que dans ces trois structures.
        unsafe {
            let (mut repos, mut noyau, mut prog): (FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
            if GetSystemTimes(&mut repos, &mut noyau, &mut prog) == 0 {
                return (0, 0, 0, 0);
            }
            // Le temps « noyau » de Windows compte déjà le repos.
            (u(noyau) + u(prog), u(repos), 0, 0)
        }
    }

    fn disques() -> Vec<Value> {
        // SAFETY: les chemins sont terminés par zéro ; les sorties sont locales.
        unsafe {
            let lettres = GetLogicalDrives();
            (0..26u16).filter(|i| lettres & (1 << i) != 0).filter_map(|i| {
                let chemin = [b'A' as u16 + i, b':' as u16, b'\\' as u16, 0];
                let (mut libre, mut total) = (0u64, 0u64);
                // 3 : un disque fixe (ni lecteur réseau, ni CD).
                (GetDriveTypeW(chemin.as_ptr()) == 3 && GetDiskFreeSpaceExW(chemin.as_ptr(), std::ptr::null_mut(), &mut total, &mut libre) != 0)
                    .then(|| json!({"point": format!("{}:", (b'A' + i as u8) as char), "total": total, "utilise": total - libre}))
            }).collect()
        }
    }

    pub fn machine() -> Value {
        // SAFETY: dwLength est renseigné, comme l'exige GlobalMemoryStatusEx.
        let (m, allume) = unsafe {
            let mut m: MEMORYSTATUSEX = std::mem::zeroed();
            m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            GlobalMemoryStatusEx(&mut m);
            (m, GetTickCount64() / 1000)
        };
        // Ce qui ne change pas ne se demande qu'une fois : PowerShell est lourd.
        static FIXE: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
        let fixe = FIXE.get_or_init(|| {
            let (_, s) = crate::commun::powershell("$o=Get-CimInstance Win32_OperatingSystem;$p=Get-CimInstance Win32_Processor | Select-Object -First 1;@{s=$o.Caption;n=$o.Version;p=$p.Name} | ConvertTo-Json -Compress");
            serde_json::from_str(s.trim()).unwrap_or_default()
        });
        json!({
            "genre": "windows", "systeme": fixe["s"], "noyau": fixe["n"], "processeur": fixe["p"], "allume": allume,
            "coeurs": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
            "charge": [], "memoire": [m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys], "echange": [0, 0],
            "disques": disques(), "temperature": null, "gourmands": [], "maj": null, "redemarrer": false,
        })
    }
}

pub use ici::*;

#[cfg(test)]
mod essais {
    #[test]
    fn l_etat_est_plausible() {
        let e = super::etat();
        let (u, t) = (e["memoire"][0].as_u64().unwrap(), e["memoire"][1].as_u64().unwrap());
        assert!(u > 0 && u < t, "{e}");
        assert!((0.0..=1.0).contains(&e["cpu"].as_f64().unwrap()));
        assert!(!e["disques"].as_array().unwrap().is_empty());
    }
}
