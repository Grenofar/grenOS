//! Les Réglages ajoutés le 26 décembre : le pare-feu, les sauvegardes, le
//! clavier et la souris. Tout existait déjà dans grenOS, mais ne se réglait
//! qu'au premier démarrage, en ligne de commande, ou pas du tout.
//!
//! Comme partout ici : ce qui demande un administrateur passe par un petit
//! programme qui ne fait que ça, et qui revérifie ce qu'on lui donne.

use crate::systeme::{dire, ecrire_reglage, lire, privilegie, sortie};
use outils::sauvegarde;
use serde_json::{json, Value};
use std::process::{Command, Stdio};

const PAREFEU: &str = "/usr/lib/grenos/grenos-parefeu";
const CLAVIER: &str = "/usr/lib/grenos/grenos-clavier";
const SOURIS: &str = "/usr/lib/grenos/grenos-souris";

/// Un geste d'administrateur : ce qu'il a dit, ou pourquoi il a refusé.
pub(crate) fn en_admin(programme: &str, arguments: &[&str]) -> Result<String, String> {
    let p = privilegie();
    let s = Command::new(&p[0]).args(&p[1..]).arg(programme).args(arguments).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let derniere = |b: &[u8]| String::from_utf8_lossy(b).trim().lines().last().unwrap_or("").to_string();
    if s.status.success() {
        return Ok(derniere(&s.stdout));
    }
    let erreur = derniere(&s.stderr);
    // pkexec : 126, la demande a été fermée ; 127, le compte n'y a pas droit.
    Err(match s.status.code() {
        Some(126 | 127) => "Annulé : le mot de passe n'a pas été donné. Rien n'a changé.".into(),
        _ if erreur.is_empty() => "Le système a refusé.".into(),
        _ => erreur,
    })
}

/// Ce qui prend du temps va dans un fil : la fenêtre répond pendant ce temps.
async fn a_cote<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

// ---- Le pare-feu -----------------------------------------------------------------

#[tauri::command]
pub async fn reglages_parefeu(actif: bool) -> Result<String, String> {
    a_cote(move || {
        let r = en_admin(PAREFEU, &[if actif { "activer" } else { "desactiver" }]);
        dire(&format!("reglages securite : pare-feu {} {}", if actif { "allume" } else { "eteint" }, if r.is_ok() { "ok" } else { "REFUSE" }));
        r
    })
    .await?
}

// ---- Les sauvegardes ---------------------------------------------------------------

#[tauri::command]
pub async fn reglages_sauvegarde() -> Result<Value, String> {
    a_cote(sauvegarde::etat).await
}

#[tauri::command]
pub async fn reglages_sauvegarde_regler(actif: bool) -> Result<Value, String> {
    a_cote(move || {
        let bien = sauvegarde::regler(actif);
        dire(&format!("reglages sauvegardes : {} {}", if actif { "allumees" } else { "eteintes" }, if bien { "ok" } else { "REFUSE" }));
        if bien { Ok(sauvegarde::etat()) } else { Err("Le système a refusé : rien n'a changé.".to_string()) }
    })
    .await?
}

/// Une copie tout de suite. Le programme dit lui-même ce qu'il a fait, et sa
/// dernière ligne est le résultat (« copie … — 5 dossier(s), restauration
/// vérifiée »). Il rend 0 même quand il n'a pas pu : on compare donc les
/// copies d'avant et d'après, au lieu de croire son code.
#[tauri::command]
pub async fn reglages_sauvegarde_maintenant() -> Result<Value, String> {
    a_cote(|| {
        let avant = sauvegarde::etat();
        if avant["disque"].as_str().unwrap_or("").is_empty() {
            return Err("Aucun disque externe branché : branche une clé ou un disque USB, ouvre-le une fois, puis réessaie.".to_string());
        }
        let s = Command::new(sauvegarde::OUTIL).arg("--forcer").stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
        let texte = String::from_utf8_lossy(&s.stdout).trim().to_string();
        let mut v = sauvegarde::etat();
        v["fait"] = json!(texte.lines().last().is_some_and(|l| l.starts_with("copie ")));
        v["detail"] = json!(texte);
        dire(&format!("reglages sauvegardes : copie demandee, {}", if v["fait"] == true { "faite" } else { "PAS faite" }));
        Ok(v)
    })
    .await?
}

// ---- Le clavier --------------------------------------------------------------------

/// (disposition, variante) de /etc/default/keyboard.
pub(crate) fn clavier_de(texte: &str) -> (String, String) {
    let v = |cle: &str| {
        texte.lines().rev().find_map(|l| l.trim().strip_prefix(cle).and_then(|r| r.strip_prefix('='))).unwrap_or("").trim().trim_matches('"').to_string()
    };
    (v("XKBLAYOUT"), v("XKBVARIANT"))
}

#[tauri::command]
pub fn reglages_clavier() -> Value {
    let (disposition, variante) = clavier_de(&lire("/etc/default/keyboard"));
    let claviers = &crate::premier::donnees().claviers;
    json!({
        "claviers": claviers.iter().map(|c| c.nom.clone()).collect::<Vec<_>>(),
        // Absent : un clavier posé à la main, que la liste ne connaît pas.
        "actuel": claviers.iter().position(|c| c.disposition == disposition && c.variante == variante),
        "disposition": disposition,
    })
}

#[tauri::command]
pub async fn reglages_clavier_choisir(index: usize) -> Result<String, String> {
    let c = crate::premier::donnees().claviers.get(index).cloned().ok_or("Ce clavier n'est pas dans la liste.")?;
    a_cote(move || {
        // La machine d'abord : si elle refuse, la session ne change pas non
        // plus, et l'écran de connexion parle toujours le même clavier.
        en_admin(CLAVIER, &[&c.disposition, &c.variante])?;
        let mut a = vec![c.disposition.as_str()];
        if !c.variante.is_empty() {
            a.push(&c.variante);
        }
        let _ = Command::new("setxkbmap").args(&a).status();
        dire(&format!("reglages clavier : {} {}", c.disposition, c.variante));
        Ok(format!("C'est fait : {}. L'écran de connexion le prend aussi, au prochain démarrage.", c.nom))
    })
    .await?
}

// ---- La souris ---------------------------------------------------------------------

/// Les réglages gardés, plus le changement : une ligne « clé=valeur » chacun.
pub(crate) fn avec_souris(texte: &str, cle: &str, valeur: &str) -> Result<String, String> {
    let bien = match cle {
        "vitesse" => valeur.parse::<f32>().is_ok_and(|v| (-1.0..=1.0).contains(&v)),
        "naturel" | "pave_naturel" | "pave_toucher" => valeur == "oui" || valeur == "non",
        _ => false,
    };
    if !bien {
        return Err("Réglage inconnu.".into());
    }
    let debut = format!("{cle}=");
    let mut l: Vec<String> = texte.lines().filter(|l| !l.trim().is_empty() && !l.starts_with(&debut)).map(String::from).collect();
    l.push(format!("{debut}{valeur}"));
    Ok(l.join("\n"))
}

#[tauri::command]
pub async fn reglages_souris() -> Result<Value, String> {
    a_cote(|| serde_json::from_str(&sortie(SOURIS, &["--etat"])).unwrap_or(Value::Null)).await
}

#[tauri::command]
pub fn reglages_souris_regler(cle: String, valeur: String) -> Result<(), String> {
    let fichier = crate::systeme::dossier_reglages().join("souris");
    let neuf = avec_souris(&lire(&fichier.to_string_lossy()), &cle, &valeur)?;
    ecrire_reglage("souris", &neuf)?;
    dire(&format!("reglages souris : {cle} {valeur}"));
    // Il pose les réglages, puis reste pour les souris branchées plus tard ;
    // s'il tourne déjà, celui-ci pose et s'en va.
    crate::systeme::detacher(SOURIS, &[])
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn le_clavier_lu() {
        assert_eq!(clavier_de("# x\nXKBMODEL=\"pc105\"\nXKBLAYOUT=\"ch\"\nXKBVARIANT=\"fr\"\n"), ("ch".into(), "fr".into()));
        assert_eq!(clavier_de("XKBLAYOUT=fr\n"), ("fr".into(), "".into()));
        assert_eq!(clavier_de(""), ("".into(), "".into()));
    }

    #[test]
    fn la_souris_gardee() {
        assert_eq!(avec_souris("", "vitesse", "0.4").unwrap(), "vitesse=0.4");
        assert_eq!(avec_souris("vitesse=0.4\nnaturel=oui\n", "vitesse", "-1").unwrap(), "naturel=oui\nvitesse=-1");
        for (c, v) in [("vitesse", "2"), ("vitesse", "nan"), ("naturel", "1"), ("autre", "oui"), ("naturel", "oui\nx=y")] {
            assert!(avec_souris("", c, v).is_err(), "{c}={v}");
        }
    }
}
