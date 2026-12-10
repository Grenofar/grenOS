//! grenos-sober-manettes — Roblox reconnaît la manette (5 décembre, en Rust
//! le 9 décembre).
//!
//! Grenofar : la manette n'arrive pas à se connecter à Roblox. Roblox tourne
//! sous Linux par Sober, un Flatpak. Deux verrous, vus sur son PC :
//! 1. le conteneur (`devices=dri` seulement) : appliquer-systeme lui ouvre
//!    les manettes (`devices=input`) ;
//! 2. Sober lui-même : son config.json porte `"allow_gamepad_permission"`,
//!    faux par défaut (vinegarhq/sober #435 et #1317 : la manette marche une
//!    fois passé à vrai). Les deux ouverts, la manette marche dans Roblox.
//!
//! CE PROGRAMME passe le second à vrai, dans
//! ~/.var/app/org.vinegarhq.Sober/config/sober/config.json. Seulement Sober
//! FERMÉ, le fichier existant, UNE FOIS (~/.local/state/grenos/sober-manettes) ;
//! qui le repasse à faux ensuite garde son choix. On ne change que cette
//! valeur, dans le texte : le fichier commence par des commentaires « // »
//! que Sober tient à garder, un JSON réécrit les perdrait.
//!
//! ```text
//! grenos-sober-manettes             à l'ouverture de session : une passe
//!                                   tout de suite, puis toutes les 30 s
//!                                   tant que ce n'est pas fait
//! grenos-sober-manettes --une-fois  une passe, puis s'arrête
//! ```

use std::path::Path;

pub const SOBER: &str = "org.vinegarhq.Sober";
pub const CONFIG: &str = ".var/app/org.vinegarhq.Sober/config/sober/config.json";
pub const ETAT: &str = ".local/state/grenos/sober-manettes";
const CLE: &str = "\"allow_gamepad_permission\"";

/// Où commence la valeur de la clé (après « : »), et ce qu'elle vaut.
fn valeur(texte: &str) -> Option<(usize, bool)> {
    let mut depart = 0;
    while let Some(i) = texte[depart..].find(CLE) {
        let mut j = depart + i + CLE.len();
        let reste = &texte[j..];
        let sans_blanc = reste.trim_start();
        j += reste.len() - sans_blanc.len();
        if let Some(apres) = sans_blanc.strip_prefix(':') {
            j += 1;
            let v = apres.trim_start();
            j += apres.len() - v.len();
            let fin_de_mot = |n: usize| !v[n..].starts_with(|c: char| c.is_alphanumeric() || c == '_');
            if v.starts_with("true") && fin_de_mot(4) {
                return Some((j, true));
            }
            if v.starts_with("false") && fin_de_mot(5) {
                return Some((j, false));
            }
        }
        depart += i + CLE.len();
    }
    None
}

/// Le texte de config.json avec les manettes permises. None si elles
/// l'étaient déjà ; Err si le fichier n'a pas la forme attendue.
pub fn regler(texte: &str) -> Result<Option<String>, String> {
    match valeur(texte) {
        Some((_, true)) => Ok(None),
        Some((j, false)) => Ok(Some(format!("{}true{}", &texte[..j], &texte[j + 5..]))),
        None => {
            // Clé absente (un Sober plus ancien ou plus récent) : en tête de
            // l'objet, Sober garde les clés qu'il connaît.
            let mut position = 0;
            for ligne in texte.split_inclusive('\n') {
                if ligne.starts_with('{') {
                    let i = position + 1;
                    return Ok(Some(format!("{}\n    {CLE}: true,{}", &texte[..i], &texte[i..])));
                }
                position += ligne.len();
            }
            Err("pas d'objet JSON".into())
        }
    }
}

pub fn sober_tourne() -> bool {
    match std::process::Command::new("flatpak").args(["ps", "--columns=application"]).output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).contains(SOBER),
        Err(_) => true,
    }
}

/// Rend « fait » (noté avant), « écrit », « déjà », ou None : rien de fait,
/// à réessayer (Sober jamais lancé, ou ouvert).
pub fn passe(config: &Path, etat: &Path, tourne: &mut dyn FnMut() -> bool) -> Result<Option<&'static str>, String> {
    if etat.exists() {
        return Ok(Some("fait"));
    }
    if !config.is_file() || tourne() {
        return Ok(None);
    }
    let texte = std::fs::read_to_string(config).map_err(|e| format!("config.json : {e}"))?;
    let noter = |t: &str| crate::commun::ecrire(etat, &format!("{t}\n"), 0o644).map_err(|e| e.to_string());
    let Some(nouveau) = regler(&texte).map_err(|e| format!("config.json : {e}"))? else {
        noter("les manettes étaient déjà permises")?;
        return Ok(Some("déjà"));
    };
    let mut provisoire = config.as_os_str().to_owned();
    provisoire.push(".grenos");
    std::fs::write(&provisoire, &nouveau).map_err(|e| e.to_string())?;
    std::fs::rename(&provisoire, config).map_err(|e| e.to_string())?;
    noter("manettes permises à Sober")?;
    eprintln!("grenos: sober manettes : manettes permises à Sober");
    Ok(Some("écrit"))
}

#[cfg(test)]
mod essais {
    use super::*;

    /// Le fichier tel que Sober 1.8.0 l'écrit (en-tête abrégé).
    const SOBER_JSON: &str = "// !!! STOP !!!\n// This file is not meant to be edited by hand.\n{\n    \"allow_gamepad_permission\": false,\n    \"close_on_leave\": false,\n    \"enable_gamemode\": true,\n    \"fflags\": {\n        \"FFlagExample\": true\n    },\n    \"use_opengl\": false\n}";

    #[test]
    fn le_reglage() {
        let nouveau = regler(SOBER_JSON).unwrap().unwrap();
        assert!(nouveau.contains("\"allow_gamepad_permission\": true,"));
        assert_eq!(nouveau.replace("\"allow_gamepad_permission\": true", "\"allow_gamepad_permission\": false"), SOBER_JSON);
        assert!(nouveau.starts_with("// !!! STOP !!!"));
        assert!(nouveau.contains("\"use_opengl\": false") && nouveau.contains("\"close_on_leave\": false"));
        assert_eq!(regler(&nouveau), Ok(None));
        assert!(regler(&SOBER_JSON.replacen(": false,", ":false,", 1)).unwrap().is_some());
        let sans = SOBER_JSON.replace("    \"allow_gamepad_permission\": false,\n", "");
        let ajoute = regler(&sans).unwrap().unwrap();
        assert!(ajoute.contains("\"allow_gamepad_permission\": true,"));
        assert_eq!(ajoute.matches('{').count(), sans.matches('{').count());
        assert!(regler("// rien\n").is_err());
    }

    #[test]
    fn une_passe_complete() {
        let d = std::env::temp_dir().join(format!("grenos-sober-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let (config, etat) = (d.join("sober/config.json"), d.join("etat/sober-manettes"));
        assert_eq!(passe(&config, &etat, &mut || false), Ok(None));
        assert!(!etat.exists());
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(&config, SOBER_JSON).unwrap();
        assert_eq!(passe(&config, &etat, &mut || true), Ok(None));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), SOBER_JSON);
        assert_eq!(passe(&config, &etat, &mut || false), Ok(Some("écrit")));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), regler(SOBER_JSON).unwrap().unwrap());
        assert!(etat.exists() && !d.join("sober/config.json.grenos").exists());
        std::fs::write(&config, SOBER_JSON).unwrap();
        assert_eq!(passe(&config, &etat, &mut || false), Ok(Some("fait")));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), SOBER_JSON, "le choix de la personne reste");
        std::fs::remove_file(&etat).unwrap();
        std::fs::write(&config, regler(SOBER_JSON).unwrap().unwrap()).unwrap();
        assert_eq!(passe(&config, &etat, &mut || false), Ok(Some("déjà")));
        assert!(etat.exists());
        let _ = std::fs::remove_dir_all(d);
    }
}
