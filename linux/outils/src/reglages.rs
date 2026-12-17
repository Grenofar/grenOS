//! Les petits modules que lisent les Réglages et le magasin (portés le
//! 9 décembre de son.py, heure.py, composants.py, securite.py, maj.py,
//! partitions.py et magasin.py). Un sous-module par ancien fichier ; les
//! phrases sont celles d'avant, au mot près.

use crate::materiel::sortie_bornee;
use std::process::{Command, Stdio};
use std::time::Duration;

fn texte_de(programme: &str, arguments: &[&str], delai: u64) -> String {
    sortie_bornee(programme, arguments, Duration::from_secs(delai)).map(|(_, s)| s).unwrap_or_default()
}

/// (code, sortie, erreurs) ; None si le programme manque ou traîne.
fn courir(programme: &str, arguments: &[&str], delai: u64) -> Option<(i32, String, String)> {
    let mut e = Command::new(programme).args(arguments).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let (mut o, mut r) = (e.stdout.take()?, e.stderr.take()?);
    let lo = std::thread::spawn(move || { let mut t = String::new(); use std::io::Read; let _ = o.read_to_string(&mut t); t });
    let lr = std::thread::spawn(move || { let mut t = String::new(); use std::io::Read; let _ = r.read_to_string(&mut t); t });
    let debut = std::time::Instant::now();
    loop {
        match e.try_wait() {
            Ok(Some(s)) => return Some((s.code().unwrap_or(-1), lo.join().unwrap_or_default(), lr.join().unwrap_or_default())),
            Ok(None) if debut.elapsed() < Duration::from_secs(delai) => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = e.kill();
                let _ = e.wait();
                return None;
            }
        }
    }
}

/// Le son : par où il sort, et à quel volume (PipeWire, par pactl).
pub mod son {
    use super::texte_de;

    fn pactl(a: &[&str]) -> String {
        texte_de("pactl", a, 8)
    }

    const PROFILS: [(&str, &str); 18] = [
        ("Digital Surround 7.1 (HDMI)", "Surround numérique 7.1 (HDMI)"),
        ("Digital Surround 5.1 (HDMI)", "Surround numérique 5.1 (HDMI)"),
        ("Digital Stereo (IEC958)", "Stéréo numérique (S/PDIF)"),
        ("Digital Stereo (HDMI)", "Stéréo numérique (HDMI)"),
        ("Analog Surround 7.1", "Surround analogique 7.1"),
        ("Analog Surround 5.1", "Surround analogique 5.1"),
        ("Analog Stereo Duplex", "Stéréo analogique bidirectionnelle"),
        ("Analog Stereo Output", "Sortie stéréo analogique"),
        ("Analog Stereo Input", "Entrée stéréo analogique"),
        ("Analog Stereo", "Stéréo analogique"),
        ("Analog Mono", "Mono analogique"),
        ("Digital Stereo", "Stéréo numérique"),
        ("Line Out", "Sortie ligne"),
        ("Headphones", "Casque"),
        ("Headset", "Micro-casque"),
        ("Speakers", "Haut-parleurs"),
        ("Internal Microphone", "Micro interne"),
        ("Microphone", "Micro"),
    ];

    /// Le nom d'une sortie, entièrement en français (l'identifiant, lui,
    /// reste celui de PipeWire).
    pub fn profil_en_francais(description: &str) -> String {
        let mut d = description.to_string();
        for (anglais, francais) in PROFILS {
            if d.contains(anglais) {
                d = d.replace(anglais, francais);
            }
        }
        d
    }

    /// Les sorties de `pactl list sinks` : [(identifiant, nom lisible)].
    pub fn lire_sorties(brut: &str) -> Vec<(String, String)> {
        let (mut trouvees, mut nom) = (Vec::new(), String::new());
        for ligne in brut.lines().map(str::trim) {
            if let Some(n) = ligne.strip_prefix("Name:") {
                nom = n.trim().to_string();
            } else if let Some(d) = ligne.strip_prefix("Description:") {
                if !nom.is_empty() {
                    let lisible = profil_en_francais(d.trim());
                    trouvees.push((nom.clone(), if lisible.is_empty() { nom.clone() } else { lisible }));
                    nom.clear();
                }
            }
        }
        trouvees
    }

    pub fn sorties() -> Vec<(String, String)> {
        lire_sorties(&pactl(&["list", "sinks"]))
    }

    pub fn sortie_actuelle() -> String {
        pactl(&["info"]).lines().find_map(|l| l.strip_prefix("Default Sink:")).map(|s| s.trim().to_string()).unwrap_or_default()
    }

    /// Change la sortie, et y déplace ce qui joue déjà.
    pub fn choisir_sortie(nom: &str) {
        pactl(&["set-default-sink", nom]);
        for ligne in pactl(&["list", "short", "sink-inputs"]).lines() {
            if let Some(id) = ligne.split_whitespace().next() {
                pactl(&["move-sink-input", id, nom]);
            }
        }
    }

    fn premier_pourcentage(t: &str) -> Option<u32> {
        t.split('%').next().and_then(|avant| {
            let chiffres: String = avant.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
            chiffres.parse().ok()
        }).filter(|_| t.contains('%'))
    }

    pub fn volume() -> u32 {
        premier_pourcentage(&pactl(&["get-sink-volume", "@DEFAULT_SINK@"])).unwrap_or(0)
    }

    pub fn regler_volume(pourcentage: f64) {
        pactl(&["set-sink-volume", "@DEFAULT_SINK@", &format!("{}%", pourcentage as i64)]);
    }

    pub fn muet() -> bool {
        pactl(&["get-sink-mute", "@DEFAULT_SINK@"]).contains("yes")
    }

    pub fn basculer_muet() {
        pactl(&["set-sink-mute", "@DEFAULT_SINK@", "toggle"]);
    }

    fn vers_un_ecran(nom: &str) -> bool {
        let n = nom.to_lowercase();
        ["hdmi", "displayport", "display-port"].iter().any(|m| n.contains(m))
    }

    /// Ce qui empêche d'entendre, nommé, dans l'ordre où ça tue le son.
    pub fn diagnostic_de(liste: &[(String, String)], courante: &str, coupe: bool, niveau: u32) -> (String, Vec<String>) {
        if liste.is_empty() {
            return ("Aucune sortie audio : PipeWire ne voit aucune carte son.".into(), vec!["aucune carte son".into()]);
        }
        let lisible = liste.iter().find(|(n, _)| n == courante).map(|(_, t)| t.clone()).unwrap_or_default();
        let mut soucis = Vec::new();
        if coupe {
            soucis.push("la sortie est coupée".to_string());
        }
        if niveau < 5 {
            soucis.push(format!("le volume de la sortie est à {niveau} %"));
        }
        let autres: Vec<&str> = liste.iter().filter(|(n, _)| !vers_un_ecran(n)).map(|(_, t)| t.as_str()).collect();
        if vers_un_ecran(courante) && !autres.is_empty() {
            soucis.push(format!("le son part vers l'écran (HDMI) alors qu'une autre sortie existe : {}", autres.iter().take(2).copied().collect::<Vec<_>>().join(", ")));
        }
        let verdict = match soucis.first() {
            None => format!("Le son devrait s'entendre sur « {} ».", if !lisible.is_empty() { lisible.as_str() } else if !courante.is_empty() { courante } else { "la sortie par défaut" }),
            Some(s) => format!("Le son ne sortira pas : {s}."),
        };
        (verdict, soucis)
    }

    pub fn diagnostic() -> (String, Vec<String>) {
        let liste = sorties();
        if liste.is_empty() {
            return diagnostic_de(&liste, "", false, 0);
        }
        diagnostic_de(&liste, &sortie_actuelle(), muet(), volume())
    }

    #[cfg(test)]
    mod essais {
        use super::*;

        #[test]
        fn les_sorties_et_le_diagnostic() {
            let brut = "Sink #0\n\tState: RUNNING\n\tName: alsa_output.pci-0000_00_1f.3.analog-stereo\n\tDescription: Built-in Audio Analog Stereo\nSink #1\n\tName: alsa_output.pci-0000_01_00.1.hdmi-stereo\n\tDescription: GP108 High Definition Audio Controller Digital Stereo (HDMI)\n";
            let s = lire_sorties(brut);
            assert_eq!(s[0].1, "Built-in Audio Stéréo analogique");
            assert_eq!(s[1].1, "GP108 High Definition Audio Controller Stéréo numérique (HDMI)");
            let (v, soucis) = diagnostic_de(&s, &s[1].0, false, 50);
            assert!(v.starts_with("Le son ne sortira pas : le son part vers l'écran (HDMI)") && soucis.len() == 1, "{v}");
            let (v, _) = diagnostic_de(&s, &s[0].0, false, 50);
            assert_eq!(v, "Le son devrait s'entendre sur « Built-in Audio Stéréo analogique ».");
            assert_eq!(diagnostic_de(&s, &s[0].0, true, 0).1, ["la sortie est coupée", "le volume de la sortie est à 0 %"]);
            assert_eq!(premier_pourcentage("Volume: front-left: 42598 /  65% / -11,23 dB"), Some(65));
        }
    }
}

/// L'heure de la machine : son fuseau, et qui la règle (timedatectl).
pub mod heure {
    use super::courir;

    fn dire(a: &[&str]) -> Option<(i32, String, String)> {
        courir("timedatectl", a, 15)
    }

    /// (fuseau, automatique, synchronisée)
    pub fn etat() -> (String, bool, bool) {
        let mut v = std::collections::HashMap::new();
        if let Some((0, s, _)) = dire(&["show", "--property=Timezone", "--property=NTP", "--property=NTPSynchronized"]) {
            for l in s.lines() {
                if let Some((c, x)) = l.split_once('=') {
                    v.insert(c.to_string(), x.to_string());
                }
            }
        }
        (v.get("Timezone").cloned().unwrap_or_else(|| "Europe/Paris".into()),
         v.get("NTP").map(String::as_str) == Some("yes"),
         v.get("NTPSynchronized").map(String::as_str) == Some("yes"))
    }

    pub fn fuseaux() -> Vec<String> {
        match dire(&["list-timezones"]) {
            Some((0, s, _)) => s.lines().filter(|l| !l.trim().is_empty()).map(String::from).collect(),
            _ => ["Europe/Paris", "Europe/Brussels", "Europe/Zurich", "Europe/Luxembourg", "America/Montreal",
                  "Africa/Casablanca", "Africa/Dakar", "Indian/Reunion", "UTC"].map(String::from).to_vec(),
        }
    }

    fn reponse(r: Option<(i32, String, String)>, refus: &str) -> String {
        match r {
            None => "L'outil de date du système n'a pas répondu.".into(),
            Some((0, _, _)) => String::new(),
            Some((_, _, e)) if !e.trim().is_empty() => e.trim().to_string(),
            Some(_) => refus.into(),
        }
    }

    pub fn choisir_fuseau(nom: &str) -> String {
        reponse(dire(&["set-timezone", nom]), "Le système a refusé ce fuseau.")
    }

    pub fn horloge_automatique(actif: bool) -> String {
        reponse(dire(&["set-ntp", if actif { "true" } else { "false" }]), "Le système a refusé ce réglage.")
    }

    /// Règle l'heure à la main, au format « 2026-09-23 18:30:00 ».
    pub fn regler(date_heure: &str) -> String {
        match dire(&["set-time", date_heure]) {
            Some((c, _, e)) if c != 0 && (e.contains("NTP") || e.contains("ntp")) => {
                "Impossible tant que l'heure se règle toute seule : désactive la mise à l'heure automatique d'abord.".into()
            }
            r => reponse(r, "Le système a refusé cette heure."),
        }
    }
}

/// Les composants de la machine et leurs micrologiciels (fwupd, en JSON :
/// sa mise en page d'affichage change d'une version à l'autre).
pub mod composants {
    use super::{courir, texte_de};
    use serde::Serialize;
    use serde_json::Value;

    pub fn present() -> bool {
        courir("fwupdmgr", &["--version"], 10).is_some_and(|r| r.0 == 0)
    }

    fn nom_lisible(a: &Value) -> String {
        let nom = a.get("Name").and_then(Value::as_str).filter(|n| !n.is_empty()).unwrap_or("Composant");
        let vendeur = a.get("Vendor").and_then(Value::as_str).unwrap_or("");
        if !vendeur.is_empty() && !nom.to_lowercase().starts_with(&vendeur.to_lowercase()) {
            format!("{vendeur} {nom}")
        } else {
            nom.to_string()
        }
    }

    #[derive(Serialize, Debug, PartialEq)]
    pub struct Composant {
        pub nom: String,
        pub version: String,
        pub peut_etre_mis_a_jour: bool,
    }

    pub fn lire_composants(brut: &str) -> Vec<Composant> {
        let Ok(v) = serde_json::from_str::<Value>(brut) else { return Vec::new() };
        v.get("Devices").and_then(Value::as_array).into_iter().flatten().filter_map(|a| {
            let version = a.get("Version").and_then(Value::as_str).filter(|x| !x.is_empty())?;
            let drapeaux = a.get("Flags").and_then(Value::as_array);
            Some(Composant {
                nom: nom_lisible(a),
                version: version.into(),
                peut_etre_mis_a_jour: drapeaux.is_some_and(|d| d.iter().any(|f| f == "updatable")),
            })
        }).collect()
    }

    pub fn composants() -> Vec<Composant> {
        lire_composants(&texte_de("fwupdmgr", &["get-devices", "--json"], 25))
    }

    /// Les mises à jour disponibles : [(nom, de, vers)].
    pub fn lire_mises_a_jour(brut: &str) -> Vec<(String, String, String)> {
        let Ok(v) = serde_json::from_str::<Value>(brut) else { return Vec::new() };
        v.get("Devices").and_then(Value::as_array).into_iter().flatten().filter_map(|a| {
            let r = a.get("Releases").and_then(Value::as_array).filter(|r| !r.is_empty())?;
            let s = |x: Option<&Value>| x.and_then(Value::as_str).filter(|v| !v.is_empty()).unwrap_or("?").to_string();
            Some((nom_lisible(a), s(a.get("Version")), s(r[0].get("Version"))))
        }).collect()
    }

    pub fn mises_a_jour() -> Vec<(String, String, String)> {
        // `get-updates` rend 2 quand il n'y a rien à faire : on ne lit que la sortie.
        lire_mises_a_jour(&texte_de("fwupdmgr", &["get-updates", "--json"], 25))
    }

    /// Va chercher la liste des micrologiciels chez les constructeurs.
    pub fn rafraichir() -> bool {
        courir("fwupdmgr", &["refresh", "--force"], 120).is_some_and(|r| r.0 == 0)
    }

    #[cfg(test)]
    mod essais {
        #[test]
        fn fwupd_en_json() {
            let brut = r#"{"Devices":[{"Name":"Core™ i5-3470 CPU @ 3.20GHz","Vendor":"Intel","Version":"0x00000021","Flags":["internal","updatable"]},{"Name":"Samsung SSD","Vendor":"Samsung","Version":"1B6Q"},{"Name":"Sans version"}]}"#;
            let c = super::lire_composants(brut);
            assert_eq!(c.len(), 2);
            assert_eq!(c[0].nom, "Intel Core™ i5-3470 CPU @ 3.20GHz");
            assert!(c[0].peut_etre_mis_a_jour && !c[1].peut_etre_mis_a_jour);
            assert_eq!(c[1].nom, "Samsung SSD", "le vendeur n'est pas répété");
            let m = super::lire_mises_a_jour(r#"{"Devices":[{"Name":"BIOS","Vendor":"LENOVO","Version":"1.2","Releases":[{"Version":"1.3"}]},{"Name":"X","Releases":[]}]}"#);
            assert_eq!(m, [("LENOVO BIOS".to_string(), "1.2".to_string(), "1.3".to_string())]);
            assert!(super::lire_composants("pas du json").is_empty());
        }
    }
}

/// L'antivirus (ClamAV), et ce qu'il peut vraiment dire.
pub mod securite {
    use std::process::{Command, Stdio};

    pub const DOSSIER_SIGNATURES: &str = "/var/lib/clamav";

    pub fn present() -> bool {
        ["clamscan", "freshclam"].iter().all(|o| Command::new("which").arg(o).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()))
    }

    /// (présentes, fichiers, octets, date « AAAA-MM-JJ HH:MM » UTC)
    pub fn signatures() -> (bool, usize, u64, String) {
        use std::os::unix::fs::MetadataExt;
        let (mut n, mut octets, mut recent) = (0usize, 0u64, 0i64);
        for e in std::fs::read_dir(DOSSIER_SIGNATURES).into_iter().flatten().flatten() {
            let nom = e.file_name().to_string_lossy().into_owned();
            if !(nom.ends_with(".cvd") || nom.ends_with(".cld")) || nom.starts_with('.') {
                continue;
            }
            n += 1;
            if let Ok(m) = e.metadata() {
                octets += m.len();
                recent = recent.max(m.mtime());
            }
        }
        (n > 0, n, octets, if recent > 0 { date_utc(recent) } else { String::new() })
    }

    pub fn date_utc(t: i64) -> String {
        // SAFETY: gmtime_r n'écrit que dans `tm`.
        unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            libc::gmtime_r(&t, &mut tm);
            format!("{:04}-{:02}-{:02} {:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min)
        }
    }

    /// Le pare-feu (ufw) est-il allumé ? Lu dans son fichier, lisible par
    /// tous : pas besoin d'être administrateur pour le savoir.
    pub fn pare_feu_actif() -> bool {
        ufw_actif(&std::fs::read_to_string("/etc/ufw/ufw.conf").unwrap_or_default())
    }

    pub fn ufw_actif(conf: &str) -> bool {
        conf.lines().any(|l| {
            let l = l.trim();
            !l.starts_with('#') && l.split_once('=').is_some_and(|(k, v)| k.trim() == "ENABLED" && v.trim().trim_matches('"').eq_ignore_ascii_case("yes"))
        })
    }

    /// La base se tient-elle à jour seule ? (clamav-freshclam, armé après
    /// le premier téléchargement, voir reglages_signatures dans grenos-ui).
    pub fn maj_auto() -> bool {
        Command::new("systemctl")
            .args(["is-enabled", "--quiet", "clamav-freshclam.service"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    /// Le dossier que l'analyse parcourt : Téléchargements (celui de XDG,
    /// en français ou non). C'est par là qu'arrive presque tout fichier
    /// venu d'ailleurs — navigateur, GrenLink, pièces jointes.
    pub fn dossier_analyse() -> std::path::PathBuf {
        let recus = crate::grenlink::dossier_recus();
        recus.parent().map(|p| p.to_path_buf()).unwrap_or(recus)
    }

    /// Ce que `clamscan --infected` a trouvé : (fichiers infectés avec le nom
    /// de la menace, fichiers analysés).
    pub fn lire_analyse(sortie: &str) -> (Vec<String>, Option<u64>) {
        let infectes = sortie
            .lines()
            .filter_map(|l| l.strip_suffix(" FOUND"))
            .map(|l| match l.rsplit_once(": ") {
                Some((chemin, menace)) => format!("{chemin} — {menace}"),
                None => l.to_string(),
            })
            .collect();
        let analyses = sortie.lines().find_map(|l| l.strip_prefix("Scanned files:")).and_then(|n| n.trim().parse().ok());
        (infectes, analyses)
    }

    /// Une phrase qui dit où on en est, et qui ne ment pas.
    pub fn resume() -> String {
        if !present() {
            return "ClamAV n'est pas installé sur cette machine.".into();
        }
        let (presentes, fichiers, octets, date) = signatures();
        if !presentes {
            return "Les signatures ne sont pas encore là. Sans elles, une analyse ne trouverait rien — et dirait que tout va bien.".into();
        }
        format!("Base de {fichiers} fichier{}, {:.0} Mio, du {}.", if fichiers > 1 { "s" } else { "" }, octets as f64 / 1048576.0, if date.is_empty() { "?" } else { &date })
    }

    #[cfg(test)]
    mod essais {
        #[test]
        fn la_date() {
            assert_eq!(super::date_utc(1796415420), "2026-12-04 20:17");
        }

        #[test]
        fn le_pare_feu() {
            assert!(super::ufw_actif("# ufw.conf\nENABLED=yes\nLOGLEVEL=low\n"));
            assert!(super::ufw_actif("ENABLED = \"yes\""));
            assert!(!super::ufw_actif("ENABLED=no\n"));
            assert!(!super::ufw_actif("#ENABLED=yes\n"));
            assert!(!super::ufw_actif(""));
        }

        #[test]
        fn le_rapport_de_clamscan() {
            let sortie = "/home/lea/Téléchargements/eicar.com: Win.Test.EICAR_HDB-1 FOUND\n\
                          \n----------- SCAN SUMMARY -----------\nKnown viruses: 8700000\n\
                          Scanned files: 42\nInfected files: 1\n";
            let (infectes, analyses) = super::lire_analyse(sortie);
            assert_eq!(infectes, ["/home/lea/Téléchargements/eicar.com — Win.Test.EICAR_HDB-1"]);
            assert_eq!(analyses, Some(42));
            assert_eq!(super::lire_analyse("Scanned files: 0\n"), (vec![], Some(0)));
        }
    }
}

/// Les mises à jour en attente, d'après la dernière vérification.
pub mod maj {
    /// Combien de paquets attendent ; None quand on ne sait pas (sans réseau,
    /// « rien » et « zéro » ne sont pas la même chose).
    pub fn disponibles() -> Option<u64> {
        crate::commun::lire("/run/grenos/maj").trim().parse().ok()
    }

    pub fn derniere_verification() -> String {
        crate::commun::lire("/run/grenos/maj-date").trim().to_string()
    }
}

/// Les partitions : ce que les disques contiennent (lsblk et /sys, sans
/// droits) ; monter et démonter par udisks, au nom de la personne.
pub mod partitions {
    use super::courir;
    use crate::commun::{entier, texte};
    use serde_json::{json, Value};

    const POINTS_SYSTEME: [&str; 10] = ["/", "/boot", "/boot/efi", "/efi", "/home", "/usr", "/var", "/run/live/medium", "/run/live/persistence", "[SWAP]"];
    const LIBRE_MIN: u64 = 16 * 1024 * 1024;
    const COLONNES: &str = "NAME,PATH,TYPE,SIZE,FSTYPE,FSVER,LABEL,MOUNTPOINTS,FSUSED,FSAVAIL,MODEL,TRAN,RM,HOTPLUG,PTTYPE,PARTTYPENAME,RO";

    fn lsblk() -> Vec<Value> {
        courir("lsblk", &["-J", "-b", "-o", COLONNES], 10).and_then(|(_, s, _)| serde_json::from_str::<Value>(if s.is_empty() { "{}" } else { &s }).ok())
            .and_then(|v| v.get("blockdevices").and_then(Value::as_array).cloned()).unwrap_or_default()
    }

    fn sys(nom: &str, champ: &str) -> Option<u64> {
        crate::commun::lire(format!("/sys/class/block/{nom}/{champ}")).trim().parse().ok()
    }

    /// Un entier, ou None (null, absent, illisible) : comme _entier en Python.
    fn ent(v: Option<&Value>) -> Option<u64> {
        match v {
            Some(Value::Number(_)) | Some(Value::String(_)) => {
                let n = entier(v);
                (n > 0 || matches!(v, Some(Value::Number(x)) if x.as_u64() == Some(0)) || v.and_then(Value::as_str) == Some("0")).then_some(n)
            }
            _ => None,
        }
    }

    fn points(p: &Value) -> Vec<String> {
        p.get("mountpoints").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).filter(|m| !m.is_empty()).map(String::from).collect()
    }

    fn vrai(v: Option<&Value>) -> bool {
        matches!(v, Some(Value::Bool(true))) || v.and_then(Value::as_str) == Some("1") || v.and_then(Value::as_u64) == Some(1)
    }

    pub fn est_systeme(p: &Value) -> bool {
        points(p).iter().any(|m| POINTS_SYSTEME.contains(&m.as_str()))
            || p.get("children").and_then(Value::as_array).is_some_and(|e| e.iter().any(est_systeme))
    }

    /// Les espaces non partitionnés d'un disque : [(début, taille)] en octets.
    pub fn libres(total: u64, occupe: &mut [(u64, u64)]) -> Vec<(u64, u64)> {
        occupe.sort();
        let (mut curseur, mut trous) = (1024 * 1024u64, Vec::new());
        for &(debut, taille) in occupe.iter() {
            if debut >= curseur + LIBRE_MIN {
                trous.push((curseur, debut - curseur));
            }
            curseur = curseur.max(debut + taille);
        }
        let fin = total.saturating_sub(1024 * 1024);
        if fin >= curseur + LIBRE_MIN {
            trous.push((curseur, fin - curseur));
        }
        trous
    }

    fn partition(p: &Value) -> Value {
        let nom = texte(p.get("name"));
        let propres = points(p);
        let enfants = p.get("children").and_then(Value::as_array).cloned().unwrap_or_default();
        let porte = if !enfants.is_empty() && propres.is_empty() { enfants[0].clone() } else { p.clone() };
        let pts = if propres.is_empty() { points(&porte) } else { propres };
        let typ = texte(p.get("parttypename"));
        let chemin = Some(texte(p.get("path"))).filter(|c| !c.is_empty()).unwrap_or_else(|| format!("/dev/{nom}"));
        let windows = typ == "Microsoft reserved" || typ == "Windows recovery environment"
            || pts.first().is_some_and(|m| std::path::Path::new(m).join("Windows/System32").is_dir());
        json!({
            "chemin": chemin,
            "nom": nom,
            "taille": ent(p.get("size")).unwrap_or(0),
            "debut": sys(&nom, "start").unwrap_or(0) * 512,
            "systeme_fichiers": texte(p.get("fstype")),
            "etiquette": texte(p.get("label")),
            "montee": pts.first().filter(|m| *m != "[SWAP]").cloned().unwrap_or_default(),
            "echange": pts.iter().any(|m| m == "[SWAP]"),
            "utilise": ent(porte.get("fsused")),
            "libre": ent(porte.get("fsavail")),
            "systeme": est_systeme(p),
            "chiffree": texte(p.get("fstype")) == "crypto_LUKS",
            "lecture_seule": vrai(p.get("ro")),
            "type": typ,
            "demarrage": typ == "EFI System",
            "windows": windows,
        })
    }

    /// {'disques': [...]} — les disques, leurs partitions et l'espace libre.
    pub fn etat_de(blocs: &[Value]) -> Value {
        let mut disques = Vec::new();
        for d in blocs {
            let nom = texte(d.get("name"));
            if texte(d.get("type")) != "disk" || ["loop", "zram", "ram", "sr"].iter().any(|p| nom.starts_with(p)) {
                continue;
            }
            let Some(total) = ent(d.get("size")).filter(|t| *t > 0) else { continue };
            let parties: Vec<&Value> = d.get("children").and_then(Value::as_array).into_iter().flatten().filter(|c| texte(c.get("type")) == "part").collect();
            let mut partitions: Vec<Value> = parties.iter().map(|p| partition(p)).collect();
            partitions.sort_by_key(|x| x["debut"].as_u64().unwrap_or(0));
            let mut occupe: Vec<(u64, u64)> = parties.iter().filter_map(|p| {
                let debut = sys(&texte(p.get("name")), "start")?;
                let taille = ent(p.get("size")).filter(|t| *t > 0)?;
                Some((debut * 512, taille))
            }).collect();
            let amovible = vrai(d.get("rm")) || vrai(d.get("hotplug"));
            let modele = texte(d.get("model")).trim().to_string();
            disques.push(json!({
                "chemin": Some(texte(d.get("path"))).filter(|c| !c.is_empty()).unwrap_or_else(|| format!("/dev/{nom}")),
                "nom": nom,
                "modele": if !modele.is_empty() { modele } else if amovible { "Clé ou disque USB".into() } else { "Disque".into() },
                "liaison": texte(d.get("tran")).to_uppercase(),
                "taille": total,
                "amovible": amovible,
                "table": texte(d.get("pttype")),
                "systeme": est_systeme(d),
                "entier": !texte(d.get("fstype")).is_empty() && parties.is_empty(),
                "systeme_fichiers": texte(d.get("fstype")),
                "partitions": partitions,
                "libres": libres(total, &mut occupe).into_iter().map(|(a, t)| json!({"debut": a, "taille": t})).collect::<Vec<_>>(),
                "lecture_seule": vrai(d.get("ro")),
            }));
        }
        disques.sort_by_key(|d| (!d["systeme"].as_bool().unwrap_or(false), d["amovible"].as_bool().unwrap_or(false), d["nom"].as_str().unwrap_or("").to_string()));
        json!({"disques": disques})
    }

    pub fn etat() -> Value {
        etat_de(&lsblk())
    }

    fn udisks(geste: &str, chemin: &str) -> String {
        if !chemin.starts_with("/dev/") || chemin[5..].contains('/') {
            return "Ce périphérique n'existe pas.".into();
        }
        match courir("udisksctl", &[geste, "-b", chemin, "--no-user-interaction"], 60) {
            None => "udisksctl n'a pas répondu.".into(),
            Some((0, _, _)) => String::new(),
            Some((_, o, e)) => {
                let t = if e.trim().is_empty() { o } else { e };
                let t = t.trim();
                if t.contains("target is busy") || t.to_lowercase().contains("busy") {
                    "Une application utilise encore cette partition : ferme ce qui y est ouvert, puis réessaie.".into()
                } else if t.contains("NotAuthorized") {
                    "Il faut un compte administrateur pour cette partition.".into()
                } else {
                    t.lines().last().filter(|l| !l.is_empty()).unwrap_or("Le système a refusé.").to_string()
                }
            }
        }
    }

    pub fn monter(chemin: &str) -> String {
        udisks("mount", chemin)
    }

    pub fn demonter(chemin: &str) -> String {
        let e = etat();
        let systeme = e["disques"].as_array().into_iter().flatten().flat_map(|d| d["partitions"].as_array().cloned().unwrap_or_default())
            .any(|p| p["chemin"] == chemin && p["systeme"] == true);
        if systeme {
            return "Cette partition fait tourner grenOS : on ne la démonte pas.".into();
        }
        udisks("unmount", chemin)
    }

    #[cfg(test)]
    mod essais {
        use super::*;

        #[test]
        fn l_espace_libre() {
            let mut occ = vec![(1024 * 1024, 300 * 1024 * 1024), (400 * 1024 * 1024, 100 * 1024 * 1024)];
            let t = libres(1024 * 1024 * 1024, &mut occ);
            assert_eq!(t, [(301 * 1024 * 1024, 99 * 1024 * 1024), (500 * 1024 * 1024, 523 * 1024 * 1024)]);
        }

        #[test]
        fn le_systeme_et_les_disques() {
            let blocs: Vec<Value> = serde_json::from_value(json!([
                {"name": "sda", "path": "/dev/sda", "type": "disk", "size": 2000398934016u64, "model": "ST2000DL003", "rm": false, "hotplug": false, "ro": false,
                 "children": [{"name": "sda2", "path": "/dev/sda2", "type": "part", "size": 1000, "fstype": "ext4", "mountpoints": ["/mnt/x"]}]},
                {"name": "nvme0n1", "path": "/dev/nvme0n1", "type": "disk", "size": 1000204886016u64, "model": "KINGSTON", "rm": false, "hotplug": false,
                 "children": [{"name": "nvme0n1p2", "type": "part", "size": 1000, "mountpoints": ["/"]}]},
                {"name": "loop0", "type": "loop", "size": 100},
            ])).unwrap();
            let e = etat_de(&blocs);
            let d = e["disques"].as_array().unwrap();
            assert_eq!(d.len(), 2);
            assert_eq!(d[0]["nom"], "nvme0n1", "le disque du système d'abord");
            assert_eq!(d[0]["partitions"][0]["chemin"], "/dev/nvme0n1p2");
            assert_eq!(d[1]["partitions"][0]["montee"], "/mnt/x");
            assert_eq!(d[1]["partitions"][0]["utilise"], Value::Null);
        }
    }
}

/// GrenPlace : le catalogue, et ce qui a une mise à jour.
pub mod magasin {
    use super::courir;
    use serde_json::{json, Value};
    use std::collections::HashSet;

    pub const CATALOGUE_EN_LIGNE: &str = "https://github.com/Grenofar/grenOS/releases/download/depot-apt/magasin.json";
    pub const CATALOGUE_LIVRE: &str = "/usr/share/grenos/catalogue.json";

    fn identifiant_valable(i: &str) -> bool {
        i.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
            && i.chars().all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
    }

    pub fn fiche_valable(a: &Value) -> bool {
        matches!(a.get("source").and_then(Value::as_str), Some("flatpak" | "apt"))
            && identifiant_valable(a.get("identifiant").and_then(Value::as_str).unwrap_or(""))
            && a.get("slug").is_some_and(|s| !s.is_null() && s != "" && s != false)
            && a.get("nom").is_some_and(|s| !s.is_null() && s != "" && s != false)
    }

    fn valables(donnees: &Value) -> Vec<Value> {
        donnees.get("applications").and_then(Value::as_array).into_iter().flatten().filter(|a| fiche_valable(a)).cloned().collect()
    }

    /// Les trois sources, dans l'ordre : en ligne, la copie gardée, celle de
    /// l'image. Le magasin s'ouvre toujours.
    pub fn catalogue() -> Value {
        let cache = crate::commun::maison().join(".cache/grenos");
        let garde = cache.join("catalogue.json");
        if let Some((0, texte, _)) = courir("curl", &["-fsSL", "--max-time", "8", "-A", "GrenPlace", CATALOGUE_EN_LIGNE], 12) {
            if let Ok(donnees) = serde_json::from_str::<Value>(&texte) {
                let apps = valables(&donnees);
                if !apps.is_empty() {
                    let _ = crate::commun::ecrire(&garde, &donnees.to_string(), 0o644);
                    return json!({"applications": apps, "origine": "en ligne"});
                }
            }
        }
        for (chemin, origine) in [(garde.to_string_lossy().into_owned(), "dernier connu"), (CATALOGUE_LIVRE.to_string(), "livré avec l'image")] {
            let Ok(donnees) = serde_json::from_str::<Value>(&crate::commun::lire(&chemin)) else { continue };
            let apps = valables(&donnees);
            if !apps.is_empty() {
                return json!({"applications": apps, "origine": origine});
            }
        }
        json!({"applications": [], "origine": "introuvable"})
    }

    fn est_id_flatpak(m: &str) -> bool {
        let parties: Vec<&str> = m.split('.').collect();
        parties.len() >= 2 && parties.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
    }

    /// Les identifiants Flatpak d'une sortie de `remote-ls`.
    pub fn ids_flatpak(sortie: &str) -> HashSet<String> {
        let mut trouves = HashSet::new();
        for ligne in sortie.lines().map(str::trim) {
            if ligne.is_empty() || ["application", "ref", "id"].contains(&ligne.to_lowercase().as_str()) {
                continue;
            }
            if let Some(m) = ligne.split([' ', '\t']).filter(|m| !m.is_empty()).find(|m| est_id_flatpak(m)) {
                trouves.insert(m.to_string());
            }
        }
        trouves
    }

    /// Les paquets qu'apt remplacerait (lignes « Inst » de `apt-get -s`).
    pub fn paquets_apt(sortie: &str) -> HashSet<String> {
        sortie.lines().filter_map(|l| {
            let l = l.trim();
            let reste = l.strip_prefix("Inst")?;
            if !reste.starts_with(char::is_whitespace) {
                return None;
            }
            let mut mots = reste.split_whitespace();
            let nom = mots.next()?;
            // « Inst\s+(\S+)\s » : il faut quelque chose après le nom.
            (reste.trim_start().len() > nom.len()).then(|| nom.to_string())
        }).collect()
    }

    /// Parmi ces fiches, les slugs de celles qui ont une mise à jour : une
    /// question par source, puis on croise.
    pub fn retards(applications: &[Value]) -> Vec<Value> {
        let a_source = |s: &str| applications.iter().any(|a| a.get("source").and_then(Value::as_str) == Some(s));
        let flatpaks = if a_source("flatpak") {
            ids_flatpak(&courir("flatpak", &["remote-ls", "--updates", "--app", "--columns=application"], 90).map(|r| r.1).unwrap_or_default())
        } else {
            HashSet::new()
        };
        let paquets = if a_source("apt") { paquets_apt(&courir("apt-get", &["-s", "-q", "upgrade"], 90).map(|r| r.1).unwrap_or_default()) } else { HashSet::new() };
        applications.iter().filter(|a| {
            let id = a.get("identifiant").and_then(Value::as_str).unwrap_or("");
            match a.get("source").and_then(Value::as_str) {
                Some("flatpak") => flatpaks.contains(id),
                Some("apt") => paquets.contains(id),
                _ => false,
            }
        }).map(|a| a.get("slug").cloned().unwrap_or(Value::Null)).collect()
    }

    #[cfg(test)]
    mod essais {
        use super::*;

        #[test]
        fn les_sorties_de_flatpak_et_d_apt() {
            assert_eq!(ids_flatpak("Application\ncom.discordapp.Discord\norg.mozilla.firefox\n"), HashSet::from(["com.discordapp.Discord".to_string(), "org.mozilla.firefox".to_string()]));
            assert!(ids_flatpak("Nothing to do.\n").is_empty());
            assert!(ids_flatpak("").is_empty());
            assert_eq!(paquets_apt("NOTE: simulation\nInst openssl [3.0.1] (3.0.2 Debian:13)\nConf openssl\n"), HashSet::from(["openssl".to_string()]));
            assert!(fiche_valable(&json!({"source": "flatpak", "identifiant": "com.x.Y", "slug": "y", "nom": "Y"})));
            assert!(!fiche_valable(&json!({"source": "flatpak", "identifiant": "-x", "slug": "y", "nom": "Y"})));
            assert!(!fiche_valable(&json!({"source": "snap", "identifiant": "x", "slug": "y", "nom": "Y"})));
        }
    }
}
