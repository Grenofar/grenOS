//! grenos-installer-choix — installer des fiches du catalogue, sans écran,
//! par leur nom court (porté du Python le 9 décembre).
//!
//! L'assistant de première configuration dépose dans la file d'avant-bureau
//! ce qui a été choisi (un profil d'usage, des applications cochées). Cette
//! file s'exécute AVANT lightdm, sans serveur X : pas de GrenPlace ici.
//! Trois règles : une fiche inconnue ou une source inconnue ne fait rien
//! (on ne devine pas) ; on ne commence jamais ce qu'on ne peut pas finir
//! dans le budget (la file coupe à 600 s, au milieu d'un dpkg ce serait
//! casser la machine) ; on dit ce qu'on a fait, fiche par fiche. Et le
//! programme rend TOUJOURS 0 : une application manquante n'empêche jamais
//! le bureau de s'ouvrir.
//!
//! ```text
//! grenos-installer-choix vscode,git,steam
//! ```

use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

pub const CATALOGUE: &str = "/usr/share/grenos/catalogue.json";
/// En dessous des 600 s de la file d'avant-bureau.
pub const BUDGET: f64 = 480.0;
pub const DELAI: f64 = 240.0;

pub fn dire(texte: &str) {
    println!("grenos-installer-choix : {texte}");
}

/// Le catalogue, par slug ; vide s'il est illisible (pas une panne ici).
pub fn fiches(texte: &str) -> HashMap<String, Value> {
    let Ok(lu) = serde_json::from_str::<Value>(texte) else {
        dire("catalogue illisible — rien ne peut etre installe");
        return HashMap::new();
    };
    let liste = lu.get("applications").cloned().unwrap_or(lu);
    liste.as_array().into_iter().flatten().filter_map(|f| {
        let nom = f.get("slug").and_then(Value::as_str).filter(|s| !s.is_empty())?;
        Some((nom.to_string(), f.clone()))
    }).collect()
}

/// Ce qu'il faut lancer pour poser cette fiche, ou None : une source
/// inconnue ne donne PAS une commande devinée.
pub fn commande_pour(fiche: &Value) -> Option<Vec<String>> {
    let id = fiche.get("identifiant").and_then(Value::as_str).filter(|i| !i.is_empty())?;
    let c: Vec<&str> = match fiche.get("source").and_then(Value::as_str)? {
        "apt" => vec!["apt-get", "install", "-y", "--no-install-recommends", id],
        "flatpak" => vec!["flatpak", "install", "-y", "--noninteractive", "flathub", id],
        _ => return None,
    };
    Some(c.into_iter().map(String::from).collect())
}

/// Pose chaque fiche nommée. Rend (posées, manquées). `horloge` et
/// `lanceur` sont des paramètres pour que le budget s'essaie sans attendre
/// huit minutes.
pub fn installer(noms: &[String], catalogue: &HashMap<String, Value>, lanceur: &mut dyn FnMut(&[String], f64) -> (i32, String),
                 horloge: &mut dyn FnMut() -> f64, budget: f64) -> (usize, usize) {
    let debut = horloge();
    let (mut poses, mut manquees) = (0, 0);
    for (rang, nom) in noms.iter().enumerate() {
        let reste = budget - (horloge() - debut);
        if reste <= 0.0 && rang > 0 {
            let attendent = &noms[rang..];
            dire(&format!("le temps imparti est ecoule : {} application(s) restent a installer depuis GrenPlace ({})", attendent.len(), attendent.join(", ")));
            manquees += attendent.len();
            break;
        }
        let Some(fiche) = catalogue.get(nom) else {
            dire(&format!("« {nom} » n'est pas au catalogue — rien a installer"));
            manquees += 1;
            continue;
        };
        let source = fiche.get("source").and_then(Value::as_str).unwrap_or("None");
        let Some(commande) = commande_pour(fiche) else {
            dire(&format!("« {nom} » : source « {source} » inconnue, on ne devine pas"));
            manquees += 1;
            continue;
        };
        let (code, detail) = lanceur(&commande, DELAI.min(reste).floor().max(30.0));
        if code == 0 {
            dire(&format!("« {nom} » installe ({source})"));
            poses += 1;
        } else {
            dire(&format!("« {nom} » a echoue (code {code}) {}", detail.chars().take(120).collect::<String>()));
            manquees += 1;
        }
    }
    (poses, manquees)
}

/// Lance pour de vrai, borné dans le temps.
pub fn lancer(commande: &[String], delai: f64) -> (i32, String) {
    use std::io::Read;
    let mut e = match std::process::Command::new(&commande[0]).args(&commande[1..]).env("DEBIAN_FRONTEND", "noninteractive")
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn() {
        Ok(e) => e,
        Err(s) => return (127, s.to_string()),
    };
    let (mut o, mut r) = (e.stdout.take().unwrap(), e.stderr.take().unwrap());
    let lo = std::thread::spawn(move || { let mut t = String::new(); let _ = o.read_to_string(&mut t); t });
    let lr = std::thread::spawn(move || { let mut t = String::new(); let _ = r.read_to_string(&mut t); t });
    let debut = std::time::Instant::now();
    loop {
        match e.try_wait() {
            Ok(Some(s)) => {
                let (so, se) = (lo.join().unwrap_or_default(), lr.join().unwrap_or_default());
                return (s.code().unwrap_or(-1), if se.trim().is_empty() { so } else { se }.trim().to_string());
            }
            Ok(None) if debut.elapsed().as_secs_f64() < delai => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = e.kill();
                let _ = e.wait();
                return (124, format!("le programme n'a pas repondu en {} s", delai as u64));
            }
        }
    }
}

#[cfg(test)]
mod essais {
    use super::*;
    use serde_json::json;

    fn faux() -> HashMap<String, Value> {
        HashMap::from([
            ("git".into(), json!({"slug": "git", "identifiant": "git", "source": "apt"})),
            ("kdenlive".into(), json!({"slug": "kdenlive", "identifiant": "org.kde.kdenlive", "source": "flatpak"})),
            ("bizarre".into(), json!({"slug": "bizarre", "identifiant": "x", "source": "snap"})),
        ])
    }

    fn noms(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn chaque_profil_ne_nomme_que_des_fiches_qui_existent() {
        let texte = crate::commun::lire(concat!(env!("CARGO_MANIFEST_DIR"), "/../data/catalogue.json"));
        let connus = fiches(&texte);
        assert!(!connus.is_empty());
        for u in crate::premier::donnees().usages {
            let absents: Vec<&String> = u.paquets.iter().filter(|p| !connus.contains_key(*p)).collect();
            assert!(absents.is_empty(), "profil « {} » : {absents:?} absent(s) du catalogue", u.cle);
        }
        assert!(!connus.contains_key("grenos-nexistepas"), "le contrôle sait voir une fiche absente");
    }

    #[test]
    fn la_commande_de_chaque_source() {
        assert_eq!(commande_pour(&json!({"identifiant": "git", "source": "apt"})).unwrap()[0], "apt-get");
        let f = commande_pour(&json!({"identifiant": "org.kde.kdenlive", "source": "flatpak"})).unwrap();
        assert!(f[0] == "flatpak" && f.contains(&"org.kde.kdenlive".to_string()));
        for bancale in [json!({"identifiant": "truc", "source": "snap"}), json!({"identifiant": "", "source": "apt"}), json!({"source": "apt"})] {
            assert!(commande_pour(&bancale).is_none(), "{bancale}");
        }
    }

    #[test]
    fn installer_avec_un_lanceur_qui_ne_lance_rien() {
        let c = faux();
        let mut vues: Vec<f64> = Vec::new();
        let mut temps = 0.0;
        let mut reussit = |_: &[String], d: f64| { vues.push(d); (0, String::new()) };
        assert_eq!(installer(&noms(&["git", "kdenlive"]), &c, &mut reussit, &mut || 0.0, BUDGET), (2, 0));
        assert_eq!(installer(&noms(&["git", "grenos-nexistepas"]), &c, &mut reussit, &mut || 0.0, BUDGET), (1, 1));
        assert_eq!(installer(&noms(&["bizarre"]), &c, &mut reussit, &mut || 0.0, BUDGET), (0, 1), "une source inconnue ne lance rien");
        let mut essayes = 0;
        let mut echoue = |_: &[String], _: f64| { essayes += 1; (100, "le depot ne repond pas".to_string()) };
        assert_eq!(installer(&noms(&["git", "kdenlive"]), &c, &mut echoue, &mut || 0.0, BUDGET), (0, 2));
        assert_eq!(essayes, 2, "les deux sont essayées");
        // Le budget : une horloge qui saute de 300 s à chaque lecture.
        let mut saute = || { temps += 300.0; temps };
        let mut reussit = |_: &[String], d: f64| { vues.push(d); (0, String::new()) };
        assert_eq!(installer(&noms(&["git", "kdenlive", "git"]), &c, &mut reussit, &mut saute, 480.0), (1, 2));
        let mut zero = 0.0;
        let mut saute = || { zero += 300.0; zero };
        assert_eq!(installer(&noms(&["git"]), &c, &mut reussit, &mut saute, 0.0).0, 1, "budget nul : la première est quand même essayée");
        assert!(vues.iter().all(|d| *d <= DELAI), "{vues:?}");
    }
}
