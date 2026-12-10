//! Ce que la machine sait dire d'elle-même — et ce qu'on peut lui faire dire
//! (porté de sante.py le 9 décembre).
//!
//! Deux moitiés : LIRE (température, disques, réseau, USB, batterie, unités
//! en échec — gratuit, ce que grenHub affiche) et ÉPROUVER (faire calculer
//! le processeur, écrire et relire la mémoire et le disque, joindre le
//! réseau — le mode diagnostic, seulement quand on le demande).
//!
//! Deux règles : aucune mesure pendant la construction d'une fenêtre (toute
//! lecture qui lance un programme est bornée), et chaque essai rend un
//! verdict qui peut valoir « raté ».

use crate::commun::{lire, maison};
use crate::materiel::sortie_bornee;
use serde::Serialize;
use std::path::Path;
use std::time::{Duration, Instant};

const ZERO_ABSOLU: f64 = -273.15;

fn l(chemin: impl AsRef<Path>) -> String {
    lire(chemin).trim().to_string()
}

fn dossiers(racine: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(racine).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    v.sort();
    v
}

fn entier_signe(brut: &str) -> Option<i64> {
    let s = brut.trim_start_matches('-');
    (!s.is_empty() && s.chars().all(|c| c.is_ascii_digit())).then(|| brut.parse().ok()).flatten()
}

/// « temp3_input » : (préfixe, numéro) bien formé.
fn est_fichier(nom: &str, prefixe: &str) -> bool {
    nom.strip_prefix(prefixe).and_then(|r| r.strip_suffix("_input")).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Les sondes de température, en degrés : hwmon d'abord, puis les zones ACPI
/// qui ne doublent pas une sonde déjà vue (au demi-degré près).
pub fn temperatures(racine: &Path, racine_thermal: &Path) -> Vec<(String, f64)> {
    let mut trouvees: Vec<(String, f64)> = Vec::new();
    for boitier in dossiers(racine) {
        let dossier = racine.join(&boitier);
        let famille = Some(l(dossier.join("name"))).filter(|f| !f.is_empty()).unwrap_or(boitier.clone());
        for fichier in dossiers(&dossier) {
            if !est_fichier(&fichier, "temp") {
                continue;
            }
            let Some(brut) = entier_signe(&l(dossier.join(&fichier))) else { continue };
            let degres = brut as f64 / 1000.0;
            if degres <= ZERO_ABSOLU || degres > 150.0 {
                continue;
            }
            let etiquette = l(dossier.join(fichier.replace("_input", "_label")));
            let nom = if etiquette.is_empty() { famille.clone() } else if etiquette != famille { format!("{famille} — {etiquette}") } else { etiquette };
            trouvees.push((nom, degres));
        }
    }
    for zone in dossiers(racine_thermal) {
        let dossier = racine_thermal.join(&zone);
        let Some(brut) = entier_signe(&l(dossier.join("temp"))) else { continue };
        let degres = brut as f64 / 1000.0;
        if degres <= ZERO_ABSOLU || degres > 150.0 || trouvees.iter().any(|(_, d)| (degres - d).abs() < 0.5) {
            continue;
        }
        let genre = Some(l(dossier.join("type"))).filter(|g| !g.is_empty()).unwrap_or(zone);
        trouvees.push((genre, degres));
    }
    trouvees
}

/// Les ventilateurs et leur vitesse ; zéro tour est GARDÉ (une information).
pub fn ventilateurs(racine: &Path) -> Vec<(String, u64)> {
    let mut trouves = Vec::new();
    for boitier in dossiers(racine) {
        let dossier = racine.join(&boitier);
        let famille = Some(l(dossier.join("name"))).filter(|f| !f.is_empty()).unwrap_or(boitier.clone());
        for fichier in dossiers(&dossier) {
            if !est_fichier(&fichier, "fan") {
                continue;
            }
            let Ok(tours) = l(dossier.join(&fichier)).parse::<u64>() else { continue };
            if tours > 50000 {
                continue; // un registre mal lu, pas un ventilateur
            }
            let etiquette = l(dossier.join(fichier.replace("_input", "_label")));
            let nom = if etiquette.is_empty() { format!("{famille} — {}", fichier.replace("_input", "")) } else { etiquette };
            trouves.push((nom, tours));
        }
    }
    trouves
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Batterie {
    pub nom: String,
    pub charge: Option<u32>,
    pub etat: String,
    pub sante: String,
}

/// La batterie, s'il y en a une. None sur une tour : pas une panne.
pub fn batterie(racine: &Path) -> Option<Batterie> {
    dossiers(racine).into_iter().find_map(|source| {
        let d = racine.join(&source);
        (l(d.join("type")) == "Battery").then(|| Batterie {
            charge: l(d.join("capacity")).parse().ok(),
            etat: Some(l(d.join("status"))).filter(|e| !e.is_empty()).unwrap_or_else(|| "inconnu".into()),
            sante: l(d.join("health")),
            nom: source,
        })
    })
}

/// L'adresse IPv4 d'une carte, sans lancer de programme.
pub fn adresse_de(interface: &str) -> String {
    let mut trouvee = String::new();
    // SAFETY: getifaddrs remplit une liste que freeifaddrs libère ; on ne
    // la lit qu'entre les deux.
    unsafe {
        let mut liste: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut liste) != 0 {
            return trouvee;
        }
        let mut p = liste;
        while !p.is_null() {
            let a = &*p;
            if !a.ifa_addr.is_null() && (*a.ifa_addr).sa_family as i32 == libc::AF_INET
                && std::ffi::CStr::from_ptr(a.ifa_name).to_string_lossy() == interface {
                let sin = &*(a.ifa_addr as *const libc::sockaddr_in);
                trouvee = std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)).to_string();
                break;
            }
            p = a.ifa_next;
        }
        libc::freeifaddrs(liste);
    }
    trouvee
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Carte {
    pub nom: String,
    pub genre: String,
    pub etat: String,
    pub adresse: String,
    pub materielle: String,
}

/// Les cartes réseau : leur genre, leur état, leur adresse.
pub fn cartes_reseau(racine: &Path) -> Vec<Carte> {
    dossiers(racine).into_iter().filter(|n| n != "lo").map(|nom| {
        let d = racine.join(&nom);
        let genre = if d.join("wireless").is_dir() || d.join("phy80211").exists() {
            "sans-fil"
        } else if d.join("device").exists() {
            "filaire"
        } else {
            "virtuelle"
        };
        Carte {
            genre: genre.into(),
            etat: Some(l(d.join("operstate"))).filter(|e| !e.is_empty()).unwrap_or_else(|| "inconnu".into()),
            adresse: adresse_de(&nom),
            materielle: l(d.join("address")),
            nom,
        }
    }).collect()
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Appareil {
    pub nom: String,
    pub marque: String,
    pub identifiant: String,
    pub pilotes: Vec<String>,
    pub racine: bool,
}

/// Ce qui est branché en USB, et surtout ce qui n'a pas de pilote (un pilote
/// est lié à une interface, pas à l'appareil).
pub fn peripheriques_usb(racine: &Path) -> Vec<Appareil> {
    let mut appareils = Vec::new();
    for entree in dossiers(racine) {
        if entree.contains(':') {
            continue;
        }
        let d = racine.join(&entree);
        let fabricant = l(d.join("idVendor"));
        if fabricant.is_empty() {
            continue;
        }
        let produit = l(d.join("idProduct"));
        let mut pilotes: Vec<String> = dossiers(&d).into_iter().filter(|i| i.starts_with(&format!("{entree}:")))
            .filter_map(|i| std::fs::read_link(d.join(i).join("driver")).ok())
            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
        pilotes.sort();
        pilotes.dedup();
        let nom = l(d.join("product"));
        appareils.push(Appareil {
            nom: if nom.is_empty() { format!("appareil {fabricant}:{produit}") } else { nom },
            marque: l(d.join("manufacturer")),
            identifiant: format!("{fabricant}:{produit}"),
            pilotes,
            racine: !entree.contains('.') && !entree.contains('-'),
        });
    }
    appareils
}

/// Les services que systemd n'a pas réussi à démarrer.
pub fn unites_en_echec() -> Vec<String> {
    sortie_bornee("systemctl", &["--failed", "--no-legend", "--plain", "--no-pager"], Duration::from_secs(5))
        .map(|(_, s)| s.lines().filter_map(|l| l.split_whitespace().next().filter(|u| u.ends_with(".service")).map(String::from)).collect())
        .unwrap_or_default()
}

#[derive(Serialize, Clone, Debug)]
pub struct Demarrage {
    pub debout: f64,
    pub noyau: String,
    pub version: String,
    pub nom_machine: String,
}

/// Depuis quand la machine tourne, et sur quel noyau.
pub fn demarrage() -> Demarrage {
    let debout = l("/proc/uptime").split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let version = lire("/etc/os-release").lines().find_map(|l| l.strip_prefix("VERSION=")).map(|v| v.trim().trim_matches('"').to_string()).unwrap_or_default();
    Demarrage {
        debout,
        noyau: Some(l("/proc/sys/kernel/osrelease")).filter(|n| !n.is_empty()).unwrap_or_else(|| "inconnu".into()),
        version: if version.is_empty() { "sans version".into() } else { version },
        nom_machine: Some(l("/proc/sys/kernel/hostname")).filter(|n| !n.is_empty()).unwrap_or_else(|| "grenos".into()),
    }
}

/// « 3 h 12 min », parce que « 11520 secondes » ne se lit pas.
pub fn duree_lisible(secondes: f64) -> String {
    let s = secondes.max(0.0) as u64;
    let (jours, reste) = (s / 86400, s % 86400);
    let (heures, reste) = (reste / 3600, reste % 3600);
    let minutes = reste / 60;
    if jours > 0 {
        format!("{jours} j {heures} h")
    } else if heures > 0 {
        format!("{heures} h {minutes} min")
    } else {
        format!("{minutes} min")
    }
}

// ------------------------------------------------------ ÉPROUVER (diagnostic)

pub const BON: &str = "bon";
pub const DOUTE: &str = "doute";
pub const RATE: &str = "rate";

pub type Resultat = (String, &'static str, String);

fn r(nom: &str, verdict: &'static str, detail: String) -> Resultat {
    (nom.into(), verdict, detail)
}

/// Faire travailler le processeur ~0,2 s : un contrôle de présence, pas un
/// classement de puissance.
pub fn essai_processeur() -> Resultat {
    let (coeurs, _) = crate::materiel::coeurs();
    let debut = Instant::now();
    let mut operations: u64 = 0;
    let mut total: u64 = 0;
    while debut.elapsed() < Duration::from_millis(200) {
        for i in 0..1000u64 {
            total = total.wrapping_add(std::hint::black_box(i * i));
        }
        operations += 1000;
    }
    std::hint::black_box(total);
    let duree = debut.elapsed().as_secs_f64();
    let millions = operations as f64 / duree / 1e6;
    let moyenne = l("/proc/loadavg").split_whitespace().next().unwrap_or("?").to_string();
    if millions < 1.0 {
        return r("Processeur", RATE, format!("le processeur n'a presque rien calculé en {duree} s"));
    }
    r("Processeur", BON, format!("{coeurs} cœur(s), {millions:.0} millions d'opérations par seconde, charge {moyenne}"))
}

/// Écrire un motif en mémoire et le relire à l'identique (64 Mio, jamais
/// plus du quart de ce qui est libre).
pub fn essai_memoire(mut mega: usize) -> Resultat {
    let libre = lire("/proc/meminfo").lines().find(|l| l.starts_with("MemAvailable:"))
        .and_then(|l| l.split_whitespace().nth(1)).and_then(|n| n.parse::<usize>().ok()).map(|k| k / 1024).unwrap_or(0);
    if libre > 0 && mega > libre / 4 {
        mega = (libre / 4).max(4);
    }
    let motif: Vec<u8> = (0..1024 * 1024).map(|i| (i % 256) as u8).collect();
    let mut bloc: Vec<u8> = Vec::new();
    if bloc.try_reserve_exact(motif.len() * mega).is_err() {
        return r("Mémoire", RATE, format!("impossible de réserver {mega} Mio"));
    }
    for _ in 0..mega {
        bloc.extend_from_slice(&motif);
    }
    let bloc = std::hint::black_box(bloc);
    let bon = bloc.chunks(motif.len()).all(|c| c == motif.as_slice());
    if !bon {
        return r("Mémoire", RATE, format!("{mega} Mio écrits et relus DIFFÉRENTS — la mémoire est suspecte"));
    }
    r("Mémoire", BON, format!("{mega} Mio écrits et relus à l'identique"))
}

/// Écrire un fichier dans le dossier de la personne, le relire, le comparer,
/// le retirer. (Écrire dans /tmp prouverait la mémoire.)
pub fn essai_stockage(dossier: &Path) -> Resultat {
    use std::io::{Read, Write};
    let chemin = dossier.join(".grenos-essai-disque");
    let mut motif = vec![0u8; 1024 * 1024];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut motif);
    }
    let tours = 8;
    let essai = (|| -> std::io::Result<(f64, f64, Vec<u8>)> {
        let debut = Instant::now();
        let mut f = std::fs::File::create(&chemin)?;
        for _ in 0..tours {
            f.write_all(&motif)?;
        }
        f.sync_all()?;
        let ecriture = debut.elapsed().as_secs_f64();
        let debut = Instant::now();
        let relu = std::fs::read(&chemin)?;
        Ok((ecriture, debut.elapsed().as_secs_f64(), relu))
    })();
    let _ = std::fs::remove_file(&chemin);
    let (ecriture, lecture, relu) = match essai {
        Ok(x) => x,
        Err(e) => return r("Stockage", RATE, format!("écriture impossible : {e}")),
    };
    if relu.len() != motif.len() * tours || !relu.chunks(motif.len()).all(|c| c == motif.as_slice()) {
        return r("Stockage", RATE, "ce qui a été relu ne correspond pas à ce qui a été écrit".into());
    }
    let mega = tours as f64;
    r("Stockage", BON, format!("{tours} Mio écrits à {:.0} Mio/s, relus à {:.0} Mio/s, identiques", mega / ecriture.max(0.001), mega / lecture.max(0.001)))
}

/// Résoudre un nom, puis ouvrir une connexion : « pas de réseau » et « pas
/// de DNS » se réparent autrement.
pub fn essai_reseau(adresse: &str, racine: &Path) -> Resultat {
    use std::net::{TcpStream, ToSocketAddrs};
    let cartes: Vec<Carte> = cartes_reseau(racine).into_iter().filter(|c| c.genre != "virtuelle").collect();
    let debout = cartes.iter().filter(|c| c.etat == "up").count();
    if cartes.is_empty() {
        return r("Réseau", DOUTE, "aucune carte réseau sur cette machine".into());
    }
    if debout == 0 {
        return r("Réseau", DOUTE, format!("{} carte(s), aucune connectée", cartes.len()));
    }
    let debut = Instant::now();
    let Some(ip) = (adresse, 80).to_socket_addrs().ok().and_then(|mut a| a.find(|x| x.is_ipv4())) else {
        return r("Réseau", RATE, "la carte est connectée mais aucun nom ne se résout — le DNS ne répond pas".into());
    };
    let resolution = debut.elapsed().as_secs_f64() * 1000.0;
    let debut = Instant::now();
    if TcpStream::connect_timeout(&ip, Duration::from_secs(5)).is_err() {
        return r("Réseau", RATE, format!("{adresse} se résout en {} mais ne répond pas", ip.ip()));
    }
    let contact = debut.elapsed().as_secs_f64() * 1000.0;
    r("Réseau", BON, format!("{adresse} résolu en {} ms, joint en {} ms", resolution as u64, contact as u64))
}

/// Quelle carte dessine, et par quel pilote — lu dans /sys, instantanément.
pub fn essai_graphique(racine: &Path) -> Resultat {
    let cartes: Vec<(String, String)> = dossiers(racine).into_iter()
        .filter(|e| e.strip_prefix("card").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())))
        .map(|e| {
            let pilote = std::fs::read_link(racine.join(&e).join("device/driver")).ok()
                .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
            (e, pilote)
        }).collect();
    if cartes.is_empty() {
        return r("Carte graphique", RATE, "aucune carte d'affichage — l'écran ne devrait rien montrer".into());
    }
    let detail = cartes.iter().map(|(c, p)| format!("{c} par {}", if p.is_empty() { "aucun pilote" } else { p })).collect::<Vec<_>>().join(", ");
    if cartes.iter().any(|(_, p)| p.is_empty()) {
        return r("Carte graphique", DOUTE, format!("{detail} — une carte sans pilote dessine par le processeur"));
    }
    r("Carte graphique", BON, detail)
}

/// Compter ce qui est branché, et nommer ce qui n'a pas de pilote.
pub fn essai_usb(racine: &Path) -> Resultat {
    let appareils = peripheriques_usb(racine);
    if appareils.is_empty() {
        return r("USB", DOUTE, "aucun appareil USB vu — pas même un contrôleur".into());
    }
    let orphelins: Vec<&Appareil> = appareils.iter().filter(|a| a.pilotes.is_empty()).collect();
    if !orphelins.is_empty() {
        let noms = orphelins.iter().take(3).map(|a| a.nom.as_str()).collect::<Vec<_>>().join(", ");
        return r("USB", DOUTE, format!("{} appareil(s), dont {} sans pilote : {noms}", appareils.len(), orphelins.len()));
    }
    r("USB", BON, format!("{} appareil(s), tous avec un pilote", appareils.len()))
}

/// Ce que systemd dit d'un service tombé : la raison, pas le nom.
pub fn pourquoi_de(sortie: &str) -> String {
    let champ = |c: &str| sortie.lines().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == c).map(|(_, v)| v.trim().to_string())).unwrap_or_default();
    let (resultat, code) = (champ("Result"), champ("ExecMainStatus"));
    match resultat.as_str() {
        "timeout" => "a depasse son delai".into(),
        "oom-kill" => "tue faute de memoire".into(),
        "signal" => "tue par un signal".into(),
        "exit-code" if !code.is_empty() => format!("sorti en {code}"),
        "" => "raison inconnue".into(),
        autre => autre.into(),
    }
}

pub fn pourquoi(unite: &str) -> String {
    let s = sortie_bornee("systemctl", &["show", "--no-pager", "-p", "Result", "-p", "ExecMainStatus", "-p", "ExecMainCode", unite], Duration::from_secs(5))
        .map(|(_, s)| s).unwrap_or_default();
    pourquoi_de(&s)
}

/// Est-ce que quelque chose a échoué au démarrage, et pourquoi ?
pub fn essai_services() -> Resultat {
    let echecs = unites_en_echec();
    if echecs.is_empty() {
        return r("Services", BON, "aucun service en échec".into());
    }
    let dits = echecs.iter().take(4).map(|u| format!("{u} ({})", pourquoi(u))).collect::<Vec<_>>().join(", ");
    r("Services", RATE, format!("{} service(s) en échec : {dits}", echecs.len()))
}

/// Tous les essais, dans l'ordre, en disant chacun au fur et à mesure.
pub fn diagnostic(rapporter: &mut dyn FnMut(&Resultat)) -> Vec<Resultat> {
    let essais: [(&str, Box<dyn Fn() -> Resultat>); 7] = [
        ("essai_processeur", Box::new(essai_processeur)),
        ("essai_memoire", Box::new(|| essai_memoire(64))),
        ("essai_stockage", Box::new(|| essai_stockage(&maison()))),
        ("essai_reseau", Box::new(|| essai_reseau("deb.debian.org", Path::new("/sys/class/net")))),
        ("essai_graphique", Box::new(|| essai_graphique(Path::new("/sys/class/drm")))),
        ("essai_usb", Box::new(|| essai_usb(Path::new("/sys/bus/usb/devices")))),
        ("essai_services", Box::new(essai_services)),
    ];
    let mut resultats = Vec::new();
    for (nom, essai) in essais {
        // Un essai qui tombe rend « raté » : on ne perd pas les six autres.
        let resultat = std::panic::catch_unwind(std::panic::AssertUnwindSafe(essai))
            .unwrap_or_else(|_| r(nom, RATE, "l'essai lui-même a échoué".into()));
        rapporter(&resultat);
        resultats.push(resultat);
    }
    resultats
}

/// Une phrase pour tout le rapport, et elle doit pouvoir être mauvaise.
pub fn verdict(resultats: &[Resultat]) -> (&'static str, String) {
    let noms = |v: &str| resultats.iter().filter(|x| x.1 == v).map(|x| x.0.clone()).collect::<Vec<_>>();
    let (rates, doutes) = (noms(RATE), noms(DOUTE));
    if !rates.is_empty() {
        return (RATE, format!("{} point(s) en échec : {}", rates.len(), rates.join(", ")));
    }
    if !doutes.is_empty() {
        return (DOUTE, format!("{} point(s) à surveiller : {}", doutes.len(), doutes.join(", ")));
    }
    (BON, format!("les {} points sont bons", resultats.len()))
}

#[cfg(test)]
mod essais {
    use super::*;

    fn dossier(nom: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("grenos-sante-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn les_temperatures_hwmon_puis_acpi_sans_doublon() {
        let d = dossier("thermique");
        let (hw, th) = (d.join("hwmon"), d.join("thermal"));
        std::fs::create_dir_all(hw.join("hwmon0")).unwrap();
        std::fs::write(hw.join("hwmon0/name"), "coretemp\n").unwrap();
        std::fs::write(hw.join("hwmon0/temp1_input"), "45000").unwrap();
        std::fs::write(hw.join("hwmon0/temp1_label"), "Package id 0").unwrap();
        std::fs::write(hw.join("hwmon0/temp2_input"), "-274000").unwrap(); // débranchée
        std::fs::write(hw.join("hwmon0/fan1_input"), "0").unwrap();
        for (z, t, g) in [("thermal_zone0", "45200", "x86_pkg_temp"), ("thermal_zone1", "27800", "acpitz")] {
            std::fs::create_dir_all(th.join(z)).unwrap();
            std::fs::write(th.join(z).join("temp"), t).unwrap();
            std::fs::write(th.join(z).join("type"), g).unwrap();
        }
        assert_eq!(temperatures(&hw, &th), vec![("coretemp — Package id 0".to_string(), 45.0), ("acpitz".to_string(), 27.8)]);
        assert_eq!(temperatures(&d.join("absent"), &th).len(), 2, "sans hwmon, les zones ACPI quand même");
        assert_eq!(ventilateurs(&hw), vec![("coretemp — fan1".to_string(), 0)], "un ventilateur arrêté se voit");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn les_phrases() {
        assert_eq!(duree_lisible(11520.0), "3 h 12 min");
        assert_eq!(duree_lisible(90000.0), "1 j 1 h");
        assert_eq!(duree_lisible(-5.0), "0 min");
        assert_eq!(pourquoi_de("Result=exit-code\nExecMainStatus=100\n"), "sorti en 100");
        assert_eq!(pourquoi_de("Result=timeout\n"), "a depasse son delai");
        let v = verdict(&[r("A", BON, String::new()), r("B", DOUTE, String::new())]);
        assert_eq!(v, (DOUTE, "1 point(s) à surveiller : B".to_string()));
        assert_eq!(verdict(&[r("A", BON, String::new())]).1, "les 1 points sont bons");
    }

    #[test]
    fn les_essais_peuvent_rater() {
        assert_eq!(essai_memoire(4).1, BON);
        assert_eq!(essai_processeur().1, BON);
        let d = dossier("stockage");
        assert_eq!(essai_stockage(&d).1, BON);
        assert_eq!(essai_stockage(&d.join("absent")).1, RATE, "un dossier introuvable : raté");
        assert_eq!(essai_graphique(&d).1, RATE, "aucune carte : raté");
        assert_eq!(essai_usb(&d).1, DOUTE);
        assert_eq!(essai_reseau("x", &d).1, DOUTE, "aucune carte réseau : à surveiller");
        let _ = std::fs::remove_dir_all(d);
    }
}
