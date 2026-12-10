//! Ce qu'apporte la mise à jour qui attend, et sa notification (28 novembre,
//! 5 décembre ; en Rust le 9 décembre).
//!
//! grenos-maj-nouveautes (root, après la vérification) : lit nouveautes.json
//! à côté du dépôt APT, garde ce que la machine n'a pas encore, l'écrit dans
//! /run/grenos/maj-nouveautes.json. Rend toujours 0 : sans réseau, on ne sait
//! rien, et la vérification ne doit pas tomber pour autant.
//!
//! grenos-maj-notifier (session) : dès qu'un compte > 0 paraît dans
//! /run/grenos/maj, une notification — combien, les premières nouveautés,
//! « Installer ? » (qui ouvre Mises à jour). UNE fois par démarrage (une
//! marque dans $XDG_RUNTIME_DIR). En mode « Manuelles », il se tait.

use serde::Serialize;
use serde_json::Value;
use std::path::Path;

pub const SOURCES: &str = "/etc/apt/sources.list.d/grenos.list";
pub const INSTALLEES: &str = "/usr/share/grenos/nouveautes.json";
pub const SORTIE: &str = "/run/grenos/maj-nouveautes.json";
pub const FICHIER: &str = "nouveautes.json";
pub const TAILLE_MAX: usize = 256 * 1024;
pub const COMPTE: &str = "/run/grenos/maj";
pub const ARME: &str = "/etc/systemd/system/multi-user.target.wants/grenos-maj-demarrage.service";
pub const MODE: &str = "/etc/grenos/maj-mode";
pub const MARQUE: &str = "grenos-maj-annoncee";

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Note {
    pub id: String,
    pub date: String,
    pub genre: String,
    pub titre: String,
    pub texte: String,
}

/// L'adresse du dépôt grenOS d'un grenos.list, sans « / » final.
pub fn adresse_depot(texte: &str) -> Option<String> {
    texte.lines().find_map(|ligne| {
        let ligne = ligne.split('#').next().unwrap_or("").trim();
        let mut reste = ligne.strip_prefix("deb")?;
        if !reste.starts_with(char::is_whitespace) {
            return None;
        }
        reste = reste.trim_start();
        if reste.starts_with('[') {
            reste = reste[reste.find(']')? + 1..].trim_start();
        }
        let mut mots = reste.split_whitespace();
        let adresse = mots.next().filter(|a| a.starts_with("http://") || a.starts_with("https://"))?;
        mots.next()?;
        Some(adresse.trim_end_matches('/').to_string())
    })
}

/// Les nouveautés d'un nouveautes.json qui ont tout ce qu'il faut.
pub fn notes(texte: &str) -> Result<Vec<Note>, String> {
    let v: Value = serde_json::from_str(texte).map_err(|e| e.to_string())?;
    let liste = v.get("nouveautes").and_then(Value::as_array).ok_or("pas un fichier de nouveautés")?;
    Ok(liste.iter().filter_map(|n| {
        let c = |k: &str| n.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from);
        let genre = n.get("genre").and_then(Value::as_str).filter(|g| *g == "nouveaute" || *g == "correctif").unwrap_or("nouveaute");
        let date = match n.get("date") { Some(Value::String(s)) => s.trim().to_string(), None => String::new(), Some(v) => v.to_string() };
        Some(Note { id: c("id")?, date, genre: genre.into(), titre: c("titre")?, texte: c("texte")? })
    }).collect())
}

/// Les nouveautés en ligne que la machine n'a pas, dans leur ordre.
pub fn a_venir(distantes: &[Note], installees: &[Note]) -> Vec<Note> {
    distantes.iter().filter(|n| !installees.iter().any(|i| i.id == n.id)).cloned().collect()
}

pub fn telecharger(adresse: &str) -> Result<String, String> {
    let o = std::process::Command::new("curl").args(["-fsSL", "--max-time", "20", "--max-filesize", &(TAILLE_MAX + 1).to_string(), adresse])
        .stderr(std::process::Stdio::null()).output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(format!("curl a rendu {}", o.status.code().unwrap_or(-1)));
    }
    if o.stdout.len() > TAILLE_MAX {
        return Err("fichier trop gros".into());
    }
    String::from_utf8(o.stdout).map_err(|e| e.to_string())
}

/// Écrit les nouveautés à venir. Rend leur nombre, ou None si on ne sait rien.
pub fn passe_nouveautes(sources: &Path, installees: &Path, sortie: &Path, telecharger: &mut dyn FnMut(&str) -> Result<String, String>) -> Option<usize> {
    let Some(adresse) = adresse_depot(&crate::commun::lire(sources)) else {
        eprintln!("grenos: maj-nouveautes : pas de dépôt grenOS dans {}", sources.display());
        return None;
    };
    let distantes = match telecharger(&format!("{adresse}/{FICHIER}")).and_then(|t| notes(&t)) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("grenos: maj-nouveautes : nouveautés du dépôt illisibles : {e}");
            return None;
        }
    };
    let locales = notes(&crate::commun::lire(installees)).unwrap_or_default();
    let attente = a_venir(&distantes, &locales);
    let date = crate::reglages::securite::date_utc(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0));
    let contenu = serde_json::json!({"date": date, "a_venir": attente});
    let mut tmp = sortie.as_os_str().to_owned();
    tmp.push(".tmp");
    crate::commun::ecrire(&tmp, &serde_json::to_string_pretty(&contenu).unwrap_or_default(), 0o644).ok()?;
    std::fs::rename(&tmp, sortie).ok()?;
    Some(attente.len())
}

/// Le nombre de paquets, ou None (« inconnu », vide, abîmé).
pub fn lire_compte(texte: Option<&str>) -> Option<u64> {
    texte?.trim().parse().ok()
}

/// « manuelles » ou « automatiques » (l'ancien « demander » et l'absence de
/// fichier comptent pour « automatiques »), comme maj.rs.
pub fn lire_mode(texte: Option<&str>) -> &'static str {
    if texte.map(str::trim) == Some("manuelles") { "manuelles" } else { "automatiques" }
}

/// Les titres des trois premières nouveautés à venir.
pub fn titres(texte: &str) -> Vec<String> {
    serde_json::from_str::<Value>(texte).ok().and_then(|v| v.get("a_venir").and_then(Value::as_array).cloned()).unwrap_or_default()
        .iter().filter_map(|n| n.get("titre").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(String::from)).take(3).collect()
}

/// (titre, corps) de la notification, ou None s'il n'y a rien à dire.
pub fn message(nombre: Option<u64>, mode: &str, nouveautes: &[String], arme: bool) -> Option<(String, String)> {
    let n = nombre.filter(|n| *n > 0)?;
    if mode == "manuelles" {
        return None;
    }
    let s = if n > 1 { "s" } else { "" };
    let mut corps = if arme {
        format!("{n} paquet{s}, installé{s} au prochain redémarrage, avant le bureau.")
    } else {
        format!("{n} paquet{s} à installer. Les installer maintenant ?")
    };
    if !nouveautes.is_empty() {
        corps.push_str(&format!("\nNouveau : {}", nouveautes.join(" · ")));
    }
    Some(("Mise à jour de grenOS disponible".into(), corps))
}

/// Une lecture. Rend « déjà », « annoncée », ou None : rien à dire.
pub fn passe_notifier(marque: &Path, lire: &dyn Fn(&str) -> Option<String>, arme: bool, notifier: &mut dyn FnMut(&str, &str)) -> Option<&'static str> {
    if marque.exists() {
        return Some("déjà");
    }
    let (titre, corps) = message(lire_compte(lire(COMPTE).as_deref()), lire_mode(lire(MODE).as_deref()),
                                 &titres(&lire(crate::maj_annonce::SORTIE).unwrap_or_default()), arme)?;
    // La marque AVANT la notification : notify-send attend la réponse, et une
    // session relancée entre-temps ne doit pas annoncer deux fois.
    let _ = crate::commun::ecrire(marque, &format!("{}\n", crate::commun::heure()), 0o644);
    eprintln!("grenos: maj-notifier : {}", corps.lines().next().unwrap_or(""));
    notifier(&titre, &corps);
    Some("annoncée")
}

#[cfg(test)]
mod essais {
    use super::*;

    fn n(id: &str) -> Note {
        Note { id: id.into(), date: "2026-12-09".into(), genre: "nouveaute".into(), titre: id.to_uppercase(), texte: "t".into() }
    }

    #[test]
    fn le_fichier_des_nouveautes_de_l_image() {
        let texte = crate::commun::lire(concat!(env!("CARGO_MANIFEST_DIR"), "/../config/includes.chroot/usr/share/grenos/nouveautes.json"));
        let brut: Value = serde_json::from_str(&texte).unwrap();
        let brut = brut["nouveautes"].as_array().unwrap();
        let lues = notes(&texte).unwrap();
        assert!(!lues.is_empty() && lues.len() == brut.len(), "aucune nouveauté écartée");
        let mut ids: Vec<&str> = lues.iter().map(|n| n.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), lues.len(), "des ids uniques");
        assert!(brut.iter().all(|n| matches!(n["genre"].as_str(), Some("nouveaute" | "correctif"))));
        let dates: Vec<&str> = brut.iter().map(|n| n["date"].as_str().unwrap_or("")).collect();
        assert!(dates.iter().all(|d| d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-'));
        let mut triees = dates.clone();
        triees.sort_by(|a, b| b.cmp(a));
        assert_eq!(dates, triees, "la plus récente en premier");
        assert!(lues.iter().all(|n| n.titre.chars().count() <= 90), "des titres courts");
    }

    #[test]
    fn l_adresse_du_depot_et_ce_qui_vient() {
        assert_eq!(adresse_depot("deb [signed-by=/usr/share/keyrings/grenos-apt.gpg] https://github.com/Grenofar/grenOS/releases/download/depot-apt/ ./\n").as_deref(),
                   Some("https://github.com/Grenofar/grenOS/releases/download/depot-apt"));
        assert_eq!(adresse_depot("# deb https://ancien/ stable main\ndeb https://x/apt/ stable main\n").as_deref(), Some("https://x/apt"));
        assert!(adresse_depot("").is_none() && adresse_depot("deb-src https://x stable main").is_none());
        let (a, b, c) = (n("a"), n("b"), n("c"));
        assert_eq!(a_venir(&[a.clone(), b.clone(), c.clone()], &[b.clone(), c.clone()]), [a.clone()]);
        assert_eq!(a_venir(&[a.clone(), b.clone()], &[]), [a.clone(), b.clone()]);
        assert!(a_venir(&[a.clone()], &[a.clone(), b.clone()]).is_empty());
        let abime = r#"{"nouveautes": [{"id":"a","titre":"A","texte":"t"}, {"id":"x"}, "texte", {"id":"y","titre":" ","texte":"t"}]}"#;
        assert_eq!(notes(abime).unwrap().iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["a"]);
        for mauvais in ["", "[]", "{\"autre\": 1}", "{abîmé"] {
            assert!(notes(mauvais).is_err(), "{mauvais}");
        }
    }

    #[test]
    fn une_passe_des_nouveautes() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("grenos-nouveautes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (sources, installees, sortie) = (d.join("grenos.list"), d.join("installees.json"), d.join("run/maj-nouveautes.json"));
        std::fs::write(&sources, "deb [signed-by=/k.gpg] https://github.com/Grenofar/grenOS/releases/download/depot-apt/ ./\n").unwrap();
        let en_ligne = r#"{"nouveautes": [{"id":"a","titre":"A","texte":"t"},{"id":"b","titre":"B","texte":"t"},{"id":"c","titre":"C","texte":"t"}]}"#;
        let mut demandes = Vec::new();
        assert_eq!(passe_nouveautes(&sources, &installees, &sortie, &mut |a| { demandes.push(a.to_string()); Ok(en_ligne.into()) }), Some(3));
        assert_eq!(demandes, ["https://github.com/Grenofar/grenOS/releases/download/depot-apt/nouveautes.json"]);
        let ecrit: Value = serde_json::from_str(&crate::commun::lire(&sortie)).unwrap();
        assert_eq!(ecrit["a_venir"].as_array().unwrap().len(), 3);
        assert!(ecrit["date"].as_str().is_some_and(|s| !s.is_empty()));
        assert_eq!(std::fs::metadata(&sortie).unwrap().permissions().mode() & 0o777, 0o644, "lisible par la session");
        std::fs::write(&installees, r#"{"nouveautes": [{"id":"b","titre":"B","texte":"t"},{"id":"c","titre":"C","texte":"t"}]}"#).unwrap();
        assert_eq!(passe_nouveautes(&sources, &installees, &sortie, &mut |_| Ok(en_ligne.into())), Some(1));
        let avant = crate::commun::lire(&sortie);
        assert_eq!(passe_nouveautes(&sources, &installees, &sortie, &mut |_| Err("hors ligne".into())), None);
        assert_eq!(crate::commun::lire(&sortie), avant, "réseau en panne : rien n'est réécrit");
        assert_eq!(passe_nouveautes(&sources, &installees, &sortie, &mut |_| Ok("<html>404</html>".into())), None);
        std::fs::remove_file(&sources).unwrap();
        assert_eq!(passe_nouveautes(&sources, &installees, &sortie, &mut |_| Ok(en_ligne.into())), None);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn la_notification() {
        assert_eq!(lire_compte(Some("12\n")), Some(12));
        assert_eq!(lire_compte(Some("0")), Some(0));
        assert!(lire_compte(Some("inconnu\n")).is_none() && lire_compte(Some("")).is_none() && lire_compte(None).is_none());
        assert_eq!(lire_mode(Some("manuelles\n")), "manuelles");
        assert_eq!(lire_mode(None), "automatiques");
        assert_eq!(lire_mode(Some("demander")), "automatiques");
        let a_venir = r#"{"a_venir": [{"titre":"A"},{"titre":"B"},{"titre":"C"},{"titre":"D"}]}"#;
        assert_eq!(titres(a_venir), ["A", "B", "C"]);
        assert!(titres("{abîmé").is_empty() && titres("").is_empty());
        let (titre, corps) = message(Some(37), "automatiques", &["A".into(), "B".into()], false).unwrap();
        assert!(titre == "Mise à jour de grenOS disponible" && corps.starts_with("37 paquets à installer. Les installer maintenant ?"));
        assert!(corps.ends_with("\nNouveau : A · B"));
        assert_eq!(message(Some(1), "automatiques", &[], false).unwrap().1, "1 paquet à installer. Les installer maintenant ?");
        assert!(message(Some(5), "automatiques", &[], true).unwrap().1.contains("installés au prochain redémarrage"));
        assert!(message(Some(5), "manuelles", &["A".into()], false).is_none());
        assert!(message(Some(0), "automatiques", &[], false).is_none() && message(None, "automatiques", &[], false).is_none());
    }

    #[test]
    fn une_passe_du_notifier() {
        let d = std::env::temp_dir().join(format!("grenos-notifier-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let m = d.join(MARQUE);
        let mut envoyees = 0;
        let fichiers = |compte: &'static str, mode: Option<&'static str>| move |c: &str| match c {
            COMPTE => Some(compte.to_string()),
            MODE => mode.map(String::from),
            _ => None,
        };
        assert_eq!(passe_notifier(&m, &fichiers("4\n", None), false, &mut |_, _| envoyees += 1), Some("annoncée"));
        assert!(envoyees == 1 && m.exists());
        assert_eq!(passe_notifier(&m, &fichiers("4\n", None), false, &mut |_, _| envoyees += 1), Some("déjà"));
        assert_eq!(envoyees, 1, "pas deux notifications par démarrage");
        std::fs::remove_file(&m).unwrap();
        assert_eq!(passe_notifier(&m, &fichiers("0\n", None), false, &mut |_, _| envoyees += 1), None);
        assert!(!m.exists());
        assert_eq!(passe_notifier(&m, &fichiers("4\n", Some("manuelles")), false, &mut |_, _| envoyees += 1), None);
        assert_eq!(passe_notifier(&m, &|_: &str| None, false, &mut |_, _| envoyees += 1), None, "pas encore de vérification");
        assert_eq!(envoyees, 1);
        let _ = std::fs::remove_dir_all(d);
    }
}
