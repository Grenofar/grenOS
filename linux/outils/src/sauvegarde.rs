//! La copie quotidienne sur un disque externe (grenos-sauvegarde), lue et
//! réglée. Partagé par `gren sauvegarde` et Réglages › Sauvegardes
//! (26 décembre).
//!
//! L'ÉTEINDRE NE L'ÉTEIGNAIT PAS TOUJOURS. L'assistant du premier démarrage
//! allume le minuteur pour tous les comptes (`systemctl --global enable`) :
//! `systemctl --user disable` n'y touche pas, et la copie reprenait à la
//! session suivante. On le masque alors pour ce compte, et l'allumer démasque.

use serde_json::{json, Value};
use std::process::{Command, Stdio};

pub const OUTIL: &str = "/usr/lib/grenos/grenos-sauvegarde";
const MINUTEUR: &str = "grenos-sauvegarde.timer";

fn systemctl(a: &[&str]) -> bool {
    Command::new("systemctl").arg("--user").args(a).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

pub fn active() -> bool {
    Command::new("systemctl").args(["--user", "is-enabled", MINUTEUR]).output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "enabled")
}

/// Allume ou éteint, et dit si c'est vraiment le cas ensuite.
pub fn regler(oui: bool) -> bool {
    if oui {
        systemctl(&["unmask", MINUTEUR]);
        systemctl(&["enable", "--now", MINUTEUR]);
    } else {
        systemctl(&["disable", "--now", MINUTEUR]);
        if active() {
            systemctl(&["mask", "--now", MINUTEUR]);
        }
    }
    active() == oui
}

/// « 2026-12-26_0130 » → « 26/12/2026 à 01:30 ».
pub fn date_lisible(nom: &str) -> Option<String> {
    let (jour, heure) = nom.split_once('_')?;
    let j: Vec<&str> = jour.split('-').collect();
    let chiffres = |t: &str, n: usize| t.len() == n && t.bytes().all(|c| c.is_ascii_digit());
    let bien = j.len() == 3 && chiffres(j[0], 4) && chiffres(j[1], 2) && chiffres(j[2], 2) && chiffres(heure, 4);
    bien.then(|| format!("{}/{}/{} à {}:{}", j[2], j[1], j[0], &heure[..2], &heure[2..]))
}

/// Ce que dit `grenos-sauvegarde --etat`, une ligne « clé : valeur » à la fois.
pub fn lire_etat(texte: &str) -> Value {
    let valeur = |cle: &str| texte.lines().find_map(|l| l.strip_prefix(cle).and_then(|r| r.strip_prefix(" : "))).unwrap_or("").trim().to_string();
    let copies = valeur("Copies");
    let (nombre, dossier) = copies.split_once(", dans ").unwrap_or((&copies, ""));
    json!({
        "disque": valeur("Disque"),
        "copies": nombre.trim().parse::<u64>().unwrap_or(0),
        "dossier": dossier,
        "derniere": date_lisible(&valeur("Dernière")),
        "chiffre": valeur("Chiffré").starts_with("oui"),
    })
}

pub fn etat() -> Value {
    let texte = Command::new(OUTIL).arg("--etat").stdin(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let mut v = lire_etat(&texte);
    v["active"] = json!(active());
    v["presente"] = json!(std::path::Path::new(OUTIL).exists());
    v
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn l_etat() {
        let v = lire_etat("Chiffré : non — Disques › Formater, case « chiffré », le rend sûr si on le perd\n\
                           Disque : /media/lea/COPIES\nCopies : 3, dans /media/lea/COPIES/grenOS-sauvegardes/grenos-lea\nDernière : 2026-12-26_0130\n");
        assert_eq!(v["disque"], "/media/lea/COPIES");
        assert_eq!(v["copies"], 3);
        assert_eq!(v["dossier"], "/media/lea/COPIES/grenOS-sauvegardes/grenos-lea");
        assert_eq!(v["derniere"], "26/12/2026 à 01:30");
        assert_eq!(v["chiffre"], false);
    }

    #[test]
    fn sans_disque() {
        let v = lire_etat("Aucun disque externe branché.\n");
        assert_eq!((v["disque"].as_str(), v["copies"].as_u64()), (Some(""), Some(0)));
        assert!(v["derniere"].is_null());
    }

    #[test]
    fn les_dates() {
        assert_eq!(date_lisible("2026-12-26_0130").as_deref(), Some("26/12/2026 à 01:30"));
        for faux in ["", "2026-12-26", "2026-12-26_0130.partielle", "2026-12-26_é1"] {
            assert_eq!(date_lisible(faux), None, "{faux}");
        }
    }
}
