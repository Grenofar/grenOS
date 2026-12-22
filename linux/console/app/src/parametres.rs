//! Les réglages du PC, à la manette : le son et l'écran, et les fenêtres de
//! réglage de grenOS pour tout le reste.
//!
//! Le Wi-Fi et le Bluetooth (connexions.rs), les applications à supprimer
//! (desinstaller.rs), le son et l'écran (outils/reglages.rs, ecran.rs) sont
//! ceux de Paramètres, inclus tels quels : un réglage changé ici est le même
//! que changé depuis le bureau.

use crate::ecran;
use crate::materiel::sortie_bornee;
use crate::reglages::son;
use crate::systeme::dire;
use serde_json::{json, Value};
use std::time::Duration;

fn pactl(arguments: &[&str]) -> String {
    sortie_bornee("pactl", arguments, Duration::from_secs(8)).map(|(_, s)| s).unwrap_or_default()
}

// ---------------------------------------------------------------- le son

/// Les micros : les sources, sans les « moniteurs » (l'écho de chaque sortie).
fn micros_de(brut: &str) -> Vec<(String, String)> {
    son::lire_sorties(brut).into_iter().filter(|(nom, _)| !nom.ends_with(".monitor")).collect()
}

#[tauri::command]
pub async fn console_son() -> Value {
    json!({
        "sorties": son::sorties(), "sortie": son::sortie_actuelle(), "volume": son::volume(), "muet": son::muet(),
        "micros": micros_de(&pactl(&["list", "sources"])), "micro": pactl(&["get-default-source"]).trim(),
    })
}

#[tauri::command]
pub async fn console_son_regler(geste: String, valeur: String) -> Result<Value, String> {
    match geste.as_str() {
        "volume" => son::regler_volume(valeur.trim().parse::<f64>().map_err(|_| "volume illisible")?.clamp(0.0, 100.0)),
        "muet" => { if son::muet() != (valeur == "oui") { son::basculer_muet() } }
        "sortie" if son::sorties().iter().any(|(n, _)| *n == valeur) => son::choisir_sortie(&valeur),
        "micro" if micros_de(&pactl(&["list", "sources"])).iter().any(|(n, _)| *n == valeur) => {
            pactl(&["set-default-source", &valeur]);
            for id in pactl(&["list", "short", "source-outputs"]).lines().filter_map(|l| l.split_whitespace().next()) {
                pactl(&["move-source-output", id, &valeur]);
            }
        }
        "sortie" | "micro" => return Err("Cet appareil n'est plus branché.".into()),
        _ => return Err("réglage inconnu".into()),
    }
    dire(&format!("son : {geste}"));
    Ok(console_son().await)
}

// --------------------------------------------------------------- l'écran

/// Les écrans allumés, leurs définitions (la plus grande d'abord) et, pour
/// chacune, les fréquences que l'écran annonce : rien au-delà de ses limites.
fn ecrans_de(sorties: &[ecran::Sortie], reference: impl Fn(&str) -> String) -> Value {
    json!(sorties.iter().filter(|s| s.allume).map(|s| {
        let mut modes = s.modes.clone();
        modes.sort_by_key(|m| std::cmp::Reverse(ecran::surface(&m.taille)));
        json!({
            "nom": s.nom, "reference": reference(&s.nom), "principal": s.principal, "taille": s.actuelle, "taux": s.taux,
            "modes": modes.iter().map(|m| json!({
                "taille": m.taille,
                "taux": ecran::frequences_proposees_avec(&m.taux, &[]).into_iter().rev().map(|(hz, brut, _)| json!({ "hz": hz, "brut": brut })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    }).collect::<Vec<_>>())
}

#[tauri::command]
pub async fn console_ecrans() -> Value {
    let edids = ecran::edids();
    ecrans_de(&ecran::sorties(), |nom| edids.get(nom).and_then(|e| ecran::decrire_edid(e)).map(|d| d.reference).unwrap_or_default())
}

/// Cette définition est-elle de celles que l'écran annonce ?
fn annonce(sorties: &[ecran::Sortie], nom: &str, taille: &str, brut: &str) -> bool {
    sorties.iter().any(|s| s.nom == nom && s.modes.iter().any(|m| m.taille == taille && m.taux.iter().any(|t| t == brut)))
}

/// Essaie une définition SANS la garder. La page compte 15 s et rappelle avec
/// l'ancienne : un écran devenu noir revient tout seul.
#[tauri::command]
pub async fn console_ecran_essayer(nom: String, taille: String, brut: String) -> Result<(), String> {
    if !annonce(&ecran::sorties(), &nom, &taille, &brut) { return Err("Cet écran n'annonce pas cette définition.".into()); }
    let souci = ecran::appliquer(&nom, &taille, &brut, false);
    dire(&format!("écran : {taille} à {brut} {}", if souci.is_empty() { "ok" } else { "refusé" }));
    if souci.is_empty() { Ok(()) } else { Err(souci) }
}

/// « Garder » : noté comme le fait Paramètres, pour les prochaines sessions.
#[tauri::command]
pub async fn console_ecran_garder(nom: String, taille: String, brut: String) -> Result<(), String> {
    if !annonce(&ecran::sorties(), &nom, &taille, &brut) { return Err("Cet écran n'annonce pas cette définition.".into()); }
    ecran::noter(&nom, &taille, &brut);
    ecran::noter_tout();
    Ok(())
}

// -------------------------------------------- les fenêtres de réglage

/// (clé, programme, argument, classe de sa fenêtre, nom à montrer)
const FENETRES: &[(&str, &str, &str, &str, &str)] = &[
    ("tout", "grenos-parametres", "", "grenos", "Paramètres de grenOS"),
    ("reseau", "nm-connection-editor", "", "nm-connection-editor", "Réseau"),
    ("melangeur", "pavucontrol", "", "pavucontrol", "Mélangeur"),
];

/// Ouvre une fenêtre de réglage du bureau, avec le petit rond.
#[tauri::command]
pub fn console_reglage_ouvrir(app: tauri::AppHandle, cle: String) -> Result<(), String> {
    let (_, programme, argument, classe, nom) = FENETRES.iter().find(|f| f.0 == cle).ok_or("réglage inconnu")?;
    crate::applis::ouvrir_fenetre(&app, programme, argument, classe, nom)
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn les_micros_sans_l_echo_des_sorties() {
        let brut = "Source #1\n\tName: alsa_output.pci.analog-stereo.monitor\n\tDescription: Monitor of Built-in\nSource #2\n\tName: alsa_input.usb-micro\n\tDescription: Micro USB Analog Stereo\n";
        assert_eq!(micros_de(brut), [("alsa_input.usb-micro".to_string(), "Micro USB Stéréo analogique".to_string())]);
    }

    #[test]
    fn l_ecran_n_offre_que_ce_qu_il_annonce() {
        let s = ecran::lire_sorties("Screen 0: minimum 8 x 8, current 1920 x 1080, maximum 32767 x 32767\nDP-0 connected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 527mm x 296mm\n   1280x720      60.00  \n   1920x1080     60.00*+ 144.00    59.94  \nHDMI-0 disconnected (normal left inverted right x axis y axis)\n");
        let v = ecrans_de(&s, |_| "Écran".into());
        assert_eq!(v.as_array().unwrap().len(), 1);
        assert_eq!(v[0]["modes"][0]["taille"], "1920x1080");
        assert_eq!(v[0]["modes"][0]["taux"][0]["hz"], 144);
        assert_eq!(v[0]["modes"][0]["taux"].as_array().unwrap().len(), 2, "59,94 et 60 : une seule ligne");
        assert!(annonce(&s, "DP-0", "1920x1080", "144.00"));
        assert!(!annonce(&s, "DP-0", "1920x1080", "240.00") && !annonce(&s, "DP-0", "--off", "60.00"));
    }
}
