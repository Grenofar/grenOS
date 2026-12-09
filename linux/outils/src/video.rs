//! grenos-video — demander à la carte ce qu'elle décode, et le dire à
//! Firefox (porté de grenos-video et video.py le 9 décembre).
//!
//! Lancé par grenos-video.service à chaque démarrage et rejoué par
//! appliquer-systeme après chaque mise à jour. Rend TOUJOURS 0 : un réglage
//! de confort n'a pas le droit d'empêcher une machine de démarrer. Trois
//! états, trois décisions ; « on n'a pas pu savoir » ne pose RIEN.

use std::collections::BTreeSet;
use std::collections::BTreeMap;

pub const FICHIER_PREFS: &str = "/etc/firefox-esr/zz-grenos-video.js";
const ENTREE_DECODAGE: &str = "VAEntrypointVLD";
const FAMILLES: [(&str, &[&str]); 5] = [("av1", &["AV1"]), ("vp9", &["VP9"]), ("vp8", &["VP8"]), ("hevc", &["HEVC", "H265"]), ("h264", &["H264"])];

/// Les familles décodées en matériel ; None : vainfo n'a pas répondu.
pub fn profils_materiels() -> (Option<BTreeSet<String>>, String) {
    let mut sortie: Option<String> = None;
    for commande in [&["--display", "drm"][..], &[][..]] {
        let Some((_, texte)) = sortie_complete("vainfo", commande) else { continue };
        if texte.contains("VAProfile") {
            sortie = Some(texte);
            break;
        }
        if sortie.is_none() && !texte.trim().is_empty() {
            sortie = Some(texte);
        }
    }
    match sortie {
        None => (None, "vainfo introuvable".into()),
        Some(s) => {
            let (f, d) = familles_du_texte(&s);
            (Some(f), d)
        }
    }
}

/// vainfo écrit sur ses deux sorties : les deux, comme le Python.
fn sortie_complete(programme: &str, arguments: &[&str]) -> Option<(bool, String)> {
    let mut e = std::process::Command::new(programme).args(arguments).stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().ok()?;
    let (mut o, mut r) = (e.stdout.take()?, e.stderr.take()?);
    use std::io::Read;
    let lo = std::thread::spawn(move || { let mut t = String::new(); let _ = o.read_to_string(&mut t); t });
    let lr = std::thread::spawn(move || { let mut t = String::new(); let _ = r.read_to_string(&mut t); t });
    let debut = std::time::Instant::now();
    loop {
        match e.try_wait() {
            Ok(Some(s)) => return Some((s.success(), format!("{}{}", lo.join().unwrap_or_default(), lr.join().unwrap_or_default()))),
            Ok(None) if debut.elapsed().as_secs() < 12 => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => {
                let _ = e.kill();
                let _ = e.wait();
                return None;
            }
        }
    }
}

/// L'analyse, séparée du lancement — pour pouvoir l'exercer.
pub fn familles_du_texte(sortie: &str) -> (BTreeSet<String>, String) {
    if !sortie.contains("VAProfile") {
        let premiere = sortie.lines().map(str::trim).find(|l| !l.is_empty()).map(|l| l.chars().take(70).collect()).unwrap_or_default();
        return (BTreeSet::new(), if premiere == "" { "aucun profil annonce".into() } else { premiere });
    }
    let mut familles = BTreeSet::new();
    for ligne in sortie.lines().filter(|l| l.contains(ENTREE_DECODAGE)) {
        let Some(nom) = ligne.split("VAProfile").nth(1).and_then(|r| r.split_whitespace().next()) else { continue };
        let haut = nom.to_uppercase();
        if let Some((f, _)) = FAMILLES.iter().find(|(_, motifs)| motifs.iter().any(|m| haut.contains(m))) {
            familles.insert(f.to_string());
        }
    }
    let pilote = sortie.lines().find_map(|l| l.split("Driver version: ").nth(1)).map(|p| p.trim().chars().take(60).collect::<String>()).unwrap_or_default();
    (familles, if pilote.is_empty() { "pilote non nomme".into() } else { pilote })
}

/// Les préférences à poser, et la phrase qui dit pourquoi.
pub fn decision(familles: Option<&BTreeSet<String>>) -> (BTreeMap<&'static str, bool>, String) {
    let Some(f) = familles else { return (BTreeMap::new(), "carte non interrogeable, aucune preference posee".into()) };
    if f.is_empty() {
        return (BTreeMap::from([("media.av1.enabled", false)]), "aucun decodage materiel : AV1 coupe, le processeur fera du VP9".into());
    }
    let mut prefs = BTreeMap::from([("media.hardware-video-decoding.force-enabled", true)]);
    if f.contains("av1") {
        return (prefs, "AV1 decode en materiel : rien a couper".into());
    }
    prefs.insert("media.av1.enabled", false);
    (prefs, format!("AV1 non decode par cette carte : coupe, YouTube servira du {}", if f.contains("vp9") { "VP9" } else { "H.264" }))
}

/// Le fichier de préférences, avec la mesure qui l'a décidé.
pub fn texte_du_fichier(familles: Option<&BTreeSet<String>>, detail: &str, prefs: &BTreeMap<&str, bool>, verdict: &str) -> String {
    let mesure = match familles {
        None => "vainfo n'a pas répondu".to_string(),
        Some(f) => format!("décodage matériel {}", if f.is_empty() { "aucun".into() } else { f.iter().cloned().collect::<Vec<_>>().join(", ") }),
    };
    let mut lignes = vec![
        "// Écrit par grenOS à chaque démarrage. Ne pas modifier à la main :".to_string(),
        "// `grenos-video` le réécrit au démarrage suivant.".into(),
        "//".into(),
        format!("// Mesure : {mesure}"),
        format!("// Vu de vainfo : {detail}"),
        format!("// Décision : {verdict}"),
        String::new(),
    ];
    lignes.extend(prefs.iter().map(|(n, v)| format!("pref(\"{n}\", {v});")));
    if prefs.is_empty() {
        lignes.push("// Aucune préférence : la mesure ne justifiait rien.".into());
    }
    lignes.join("\n") + "\n"
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn ce_que_la_carte_decode() {
        let gt1030 = "vainfo: Driver version: VA-API NVDEC driver [direct backend]\nvainfo: Supported profile and entrypoints\n      VAProfileMPEG2Main              : VAEntrypointVLD\n      VAProfileVP9Profile0            : VAEntrypointVLD\n      VAProfileH264High               : VAEntrypointVLD\n      VAProfileHEVCMain               : VAEntrypointVLD\n      VAProfileH264High               : VAEntrypointEncSlice\n";
        let (f, pilote) = familles_du_texte(gt1030);
        assert_eq!(f.iter().map(String::as_str).collect::<Vec<_>>(), ["h264", "hevc", "vp9"]);
        assert_eq!(pilote, "VA-API NVDEC driver [direct backend]");
        let (prefs, verdict) = decision(Some(&f));
        assert_eq!(prefs.get("media.av1.enabled"), Some(&false));
        assert!(verdict.ends_with("VP9"));
        let texte = texte_du_fichier(Some(&f), &pilote, &prefs, &verdict);
        assert!(texte.contains("pref(\"media.av1.enabled\", false);") && texte.contains("// Mesure : décodage matériel h264, hevc, vp9"));
        let (rien, premiere) = familles_du_texte("libva error: vaGetDriverNameByIndex() failed\n");
        assert!(rien.is_empty() && premiere.starts_with("libva error"));
        assert_eq!(decision(Some(&BTreeSet::new())).0, BTreeMap::from([("media.av1.enabled", false)]));
        assert!(decision(None).0.is_empty(), "on ne sait pas : rien n'est posé");
        let av1: BTreeSet<String> = ["av1".to_string()].into();
        assert!(decision(Some(&av1)).1.contains("rien a couper"));
    }
}
