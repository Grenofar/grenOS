//! grenos-steam-sans-conteneur — les écrans des voitures de BeamNG.drive
//! s'affichent (4 décembre, en Rust le 9 décembre).
//!
//! Grenofar, BeamNG.drive 0.40.6 en version Linux, Steam Flatpak : un « NO
//! TEXTURE » jaune sur l'écran du volant, des écrans de tableau de bord noirs
//! ou gris, et parfois « Le processus d'interface utilisateur ne répond pas ».
//!
//! Lancé HORS du conteneur de Steam (pressure-vessel), dans le Flatpak de
//! Steam : 0 plantage en 4 minutes, l'écran du volant affiche le rapport et
//! le régime. Dans le conteneur, le rendu mêle les bibliothèques du runtime
//! à celles de l'hôte (libffi 7 et 8 chargées ensemble).
//!
//! CE PROGRAMME pose, pour BeamNG.drive, l'option de lancement LANCEMENT dans
//! userdata/<compte>/config/localconfig.vdf, là où Steam range celles qu'on
//! tape dans Propriétés › Général. Elle reçoit de Steam sa commande entière
//! (%command%) ; si elle y trouve la chaîne du runtime, elle lance le jeu
//! directement depuis son dossier, avec ses arguments, sans LD_AUDIT,
//! LD_PRELOAD ni ENABLE_VK_LAYER_VALVE_steam_overlay_1 (avec elles : SIGSEGV
//! à 7 s, essayé chez lui le 4 décembre) ; sinon (Proton) elle laisse Steam
//! lancer comme d'habitude.
//!
//! Steam FERMÉ seulement. UNE FOIS par compte : noté dans
//! ~/.local/state/grenos/steam-sans-conteneur. Une option déjà là pour ce jeu
//! est le choix de la personne : on n'y touche pas.

use super::{chemin, ecrire, garder_l_original, lire, lire_vdf, sous_dossiers, Chemin};
use std::collections::BTreeSet;
use std::path::Path;

pub const ETAT: &str = ".local/state/grenos/steam-sans-conteneur";
pub const JEU: &str = "284160";

/// Le jeu se lance par son programme Linux, depuis son dossier, avec les
/// arguments que Steam lui donne ; tout autre lancement passe tel quel.
pub const LANCEMENT: &str = "sh -c '\
n=0; for a; do n=$((n+1)); [ \"$a\" = --verb=waitforexitandrun ] && break; done; \
i=0; j=; for a; do i=$((i+1)); [ $i -eq $((n+2)) ] && j=$a; done; \
case \"$j\" in */BinLinux/BeamNG.drive.x64) \
shift $((n+1)); cd \"${1%/*}/..\" && exec env -u LD_AUDIT -u LD_PRELOAD \
-u ENABLE_VK_LAYER_VALVE_steam_overlay_1 \"$@\";; esac; \
exec \"$@\"' grenos %command%";

fn steam_bloc() -> Chemin {
    chemin(&["userlocalconfigstore", "software", "valve", "steam"])
}

fn apps() -> Chemin {
    let mut c = steam_bloc();
    c.push("apps".into());
    c
}

/// Une valeur comme Steam l'écrit dans un .vdf : \ et " échappés.
pub fn echapper(texte: &str) -> String {
    texte.replace('\\', "\\\\").replace('"', "\\\"")
}

/// L'inverse d'echapper, pour relire ce qu'on a écrit.
pub fn lire_valeur(brut: &str) -> String {
    let mut sortie = String::new();
    let mut c = brut.chars().peekable();
    while let Some(x) = c.next() {
        if x == '\\' {
            if let Some(y) = c.next() {
                sortie.push(y);
                continue;
            }
        }
        sortie.push(x);
    }
    sortie
}

/// localconfig.vdf avec l'option de lancement de BeamNG.drive.
pub fn regler(texte: &str) -> Result<(String, bool), String> {
    regler_jeu(texte, JEU, LANCEMENT)
}

/// localconfig.vdf avec l'option de lancement du jeu : (texte, changé ?).
/// Une option déjà là, même vide, est gardée.
pub fn regler_jeu(texte: &str, appid: &str, lancement: &str) -> Result<(String, bool), String> {
    let vdf = lire_vdf(texte)?;
    if !vdf.blocs.contains_key(&steam_bloc()) {
        return Err("pas de UserLocalConfigStore › Software › Valve › Steam".into());
    }
    let mut jeu = apps();
    jeu.push(appid.into());
    let mut option = jeu.clone();
    option.push("launchoptions".into());
    if vdf.valeurs.contains_key(&option) {
        return Ok((texte.to_string(), false));
    }
    let a = apps();
    let t = "\t".repeat(a.len() + 1);
    let t1 = "\t".repeat(a.len());
    let t2 = "\t".repeat(steam_bloc().len());
    let ligne = format!("\"LaunchOptions\"\t\t\"{}\"", echapper(lancement));
    let (debut, ajout) = if let Some(&(d, _)) = vdf.blocs.get(&jeu) {
        (d, format!("\n{t}{ligne}"))
    } else if let Some(&(d, _)) = vdf.blocs.get(&a) {
        (d, format!("\n{t1}\"{appid}\"\n{t1}{{\n{t}{ligne}\n{t1}}}"))
    } else {
        let d = vdf.blocs[&steam_bloc()].0;
        (d, format!("\n{t2}\"apps\"\n{t2}{{\n{t1}\"{appid}\"\n{t1}{{\n{t}{ligne}\n{t1}}}\n{t2}}}"))
    };
    Ok((format!("{}{ajout}{}", &texte[..debut], &texte[debut..]), true))
}

/// BeamNG.drive hors du conteneur, pour chaque compte (voir passe_jeu).
pub fn passe(steam: &Path, etat: &Path, tourne: &mut dyn FnMut() -> bool) -> Result<Option<&'static str>, String> {
    passe_jeu(steam, etat, JEU, LANCEMENT, "BeamNG.drive se lance hors du conteneur de Steam", tourne)
}

/// Pose l'option pour chaque compte qui ne l'a pas encore eue. Rend « fait »
/// (tous notés avant), « écrit », « déjà » (rien à changer), ou None : rien
/// de fait ou pas tout, à réessayer (Steam jamais ouvert, ou ouvert).
pub fn passe_jeu(steam: &Path, etat: &Path, appid: &str, lancement: &str, fait: &str, tourne: &mut dyn FnMut() -> bool) -> Result<Option<&'static str>, String> {
    let mut faits: BTreeSet<String> = lire(etat).map(|t| t.split_whitespace().map(String::from).collect()).unwrap_or_default();
    let mut a_voir = Vec::new();
    for config in sous_dossiers(&steam.join("userdata"), "config/localconfig.vdf") {
        let compte = config.parent().and_then(Path::parent).and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !faits.contains(&compte) {
            a_voir.push((compte, config));
        }
    }
    if a_voir.is_empty() {
        return Ok(if faits.is_empty() { None } else { Some("fait") });
    }
    let noter = |faits: &BTreeSet<String>| -> Result<(), String> {
        let texte: String = faits.iter().map(|c| format!("{c}\n")).collect();
        if let Some(d) = etat.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        ecrire(etat, &texte).map_err(|e| e.to_string())
    };
    let mut a_ecrire = Vec::new();
    for (compte, config) in a_voir {
        let texte = lire(&config).map_err(|e| format!("{} : {e}", config.display()))?;
        let (nouveau, change) = regler_jeu(&texte, appid, lancement).map_err(|e| format!("localconfig.vdf : {e}"))?;
        if change {
            a_ecrire.push((compte, config, texte, nouveau));
        } else {
            faits.insert(compte);
        }
    }
    if a_ecrire.is_empty() {
        noter(&faits)?;
        return Ok(Some("déjà"));
    }
    if tourne() {
        if !faits.is_empty() {
            noter(&faits)?;
        }
        return Ok(None);
    }
    for (compte, config, texte, nouveau) in a_ecrire {
        garder_l_original(&config, &texte).map_err(|e| e.to_string())?;
        ecrire(&config, &nouveau).map_err(|e| e.to_string())?;
        faits.insert(compte);
    }
    noter(&faits)?;
    super::dire("steam sans conteneur", fait);
    Ok(Some("écrit"))
}

#[cfg(test)]
mod essais {
    use super::*;
    use crate::steam::essais::dossier;
    use std::process::Command;

    const VRAI: &str = "\"UserLocalConfigStore\"\n{\n\t\"Broadcast\"\n\t{\n\t\t\"Permissions\"\t\t\"1\"\n\t}\n\t\"Software\"\n\t{\n\
\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"284160\"\n\t\t\t\t\t{\n\
\t\t\t\t\t\t\"LastPlayed\"\t\t\"1796415420\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n\
\t\"apps\"\n\t{\n\t\t\"284160\"\n\t\t{\n\t\t\t\"OverlayAppEnable\"\t\t\"0\"\n\t\t}\n\t}\n}\n";

    fn option(texte: &str) -> Option<String> {
        let v = lire_vdf(texte).unwrap();
        let mut c = apps();
        c.extend([JEU.to_string(), "launchoptions".into()]);
        v.valeurs.get(&c).map(|&(d, f)| lire_valeur(&texte[d..f]))
    }

    /// Ce que fait Steam : %command% remplacé, puis sh -c, dans le dossier
    /// du jeu, avec son environnement.
    fn lancer(commande_steam: &str, d: &Path) -> String {
        let o = Command::new("sh").arg("-c").arg(LANCEMENT.replace("%command%", commande_steam)).current_dir(d)
            .env("LD_AUDIT", "/nulle/part/libshared-library-guard.so").env("LD_PRELOAD", "")
            .env("ENABLE_VK_LAYER_VALVE_steam_overlay_1", "1").env("SteamAppId", "284160").output().unwrap();
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    /// Un faux programme, écrit par un `sh` à part et non par l'essai.
    ///
    /// Écrit ici avec std::fs::write, le fichier était ouvert en écriture
    /// dans CE processus ; si un autre essai lançait un programme au même
    /// instant, son fork héritait de cette écriture le temps de son exec, et
    /// exécuter le faux programme échouait : « Text file busy » (ETXTBSY),
    /// sortie vide. Vu en CI le 16 décembre (run 49872672397), et ici environ
    /// une fois sur quinze sous `cargo test`. Le processus des essais ne
    /// tient plus jamais ce fichier ouvert.
    fn executable(chemin: &Path, contenu: &str) {
        use std::io::Write;
        let mut sh = Command::new("sh")
            .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
            .arg(chemin)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        sh.stdin.take().unwrap().write_all(contenu.as_bytes()).unwrap();
        assert!(sh.wait().unwrap().success());
    }

    #[test]
    fn le_lancement() {
        let d = dossier("lancement");
        let jeu = d.join("Steam Library/common/BeamNG.drive");
        std::fs::create_dir_all(jeu.join("BinLinux")).unwrap();
        let x64 = jeu.join("BinLinux/BeamNG.drive.x64");
        executable(&x64, "#!/bin/sh\necho \"JEU|$(pwd)|$*|audit=${LD_AUDIT-absent}|preload=${LD_PRELOAD-absent}|couche=${ENABLE_VK_LAYER_VALVE_steam_overlay_1-absente}|appid=$SteamAppId\"\n");
        executable(&d.join("chaine"), "#!/bin/sh\necho \"STEAM|$*|audit=${LD_AUDIT-absent}\"\n");
        let (d_, jeu_) = (d.display(), jeu.display());
        let binaire = format!("'{jeu_}/BinLinux/BeamNG.drive.x64'");
        let native = format!("{d_}/chaine -- /s/steamrt64/reaper SteamLaunch AppId=284160 -- '/s/common/SteamLinuxRuntime_sniper'/_v2-entry-point --verb=waitforexitandrun --  {binaire} -forceCloud on");
        let sortie = lancer(&native, &d);
        let champs: Vec<&str> = sortie.split('|').collect();
        assert_eq!(champs[0], "JEU", "{sortie}");
        assert_eq!(champs[1], jeu.to_string_lossy(), "depuis son dossier");
        assert_eq!(champs[2], "-forceCloud on");
        assert!(sortie.contains("audit=absent") && sortie.contains("preload=absent") && sortie.contains("couche=absente"));
        assert!(sortie.contains("appid=284160"));
        let proton = format!("{d_}/chaine -- reaper SteamLaunch AppId=284160 -- '/s/SLR'/_v2-entry-point --verb=waitforexitandrun -- '/s/proton' waitforexitandrun '{jeu_}/Bin64/BeamNG.drive.x64.exe'");
        assert!(lancer(&proton, &d).starts_with("STEAM|"));
        assert!(lancer(&format!("{d_}/chaine -- reaper SteamLaunch AppId=284160 -- {binaire} -forceCloud on"), &d).starts_with("STEAM|"));
        assert!(lancer(&format!("{d_}/chaine --verb=waitforexitandrun -- /s/autre.x64"), &d).starts_with("STEAM|"));
        assert!(lancer(&proton, &d).ends_with("audit=/nulle/part/libshared-library-guard.so"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn le_reglage() {
        assert_eq!(option(VRAI), None);
        let (nouveau, change) = regler(VRAI).unwrap();
        assert!(change && option(&nouveau).as_deref() == Some(LANCEMENT), "se relit à l'identique");
        assert!(nouveau.contains("\t\t\t\t\t\"284160\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LaunchOptions\""));
        assert!(nouveau.contains("\t\t\"284160\"\n\t\t{\n\t\t\t\"OverlayAppEnable\"\t\t\"0\"\n\t\t}"));
        let ligne = format!("\n\t\t\t\t\t\t\"LaunchOptions\"\t\t\"{}\"", echapper(LANCEMENT));
        assert_eq!(nouveau.replacen(&ligne, "", 1), VRAI, "rien d'autre ne bouge");
        assert_eq!(regler(&nouveau).unwrap(), (nouveau.clone(), false));
        for choix in ["", "-vulkan"] {
            let deja = VRAI.replace("\"LastPlayed\"", &format!("\"LaunchOptions\"\t\t\"{choix}\"\n\t\t\t\t\t\t\"LastPlayed\""));
            assert_eq!(regler(&deja).unwrap(), (deja.clone(), false), "le choix de la personne, gardé");
        }
        let jamais = VRAI.replace("\t\t\t\t\t\"284160\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"1796415420\"\n\t\t\t\t\t}\n", "");
        let (cree, change) = regler(&jamais).unwrap();
        assert!(change && option(&cree).as_deref() == Some(LANCEMENT));
        let sans_apps = VRAI.replace("\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"284160\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"1796415420\"\n\t\t\t\t\t}\n\t\t\t\t}\n", "");
        let (cree, change) = regler(&sans_apps).unwrap();
        assert!(change && option(&cree).as_deref() == Some(LANCEMENT) && cree.matches("\"apps\"").count() == 2);
        for mauvais in ["", "\"autre\"\n{\n}\n", "\"UserLocalConfigStore\"\n{\n"] {
            assert!(regler(mauvais).is_err());
        }
    }

    #[test]
    fn une_passe_complete() {
        let d = dossier("sans-conteneur");
        let (steam, etat) = (d.join("Steam"), d.join("etat/steam-sans-conteneur"));
        assert_eq!(passe(&steam, &etat, &mut || false), Ok(None));
        assert!(!etat.exists());
        let config = steam.join("userdata/12345678/config/localconfig.vdf");
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(&config, VRAI).unwrap();
        assert_eq!(passe(&steam, &etat, &mut || true), Ok(None));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), VRAI);
        assert_eq!(passe(&steam, &etat, &mut || false), Ok(Some("écrit")));
        assert_eq!(option(&std::fs::read_to_string(&config).unwrap()).as_deref(), Some(LANCEMENT));
        assert_eq!(std::fs::read_to_string(steam.join("userdata/12345678/config/localconfig.vdf.avant-grenos")).unwrap(), VRAI);
        assert_eq!(std::fs::read_to_string(&etat).unwrap(), "12345678\n");
        // Retirée par la personne : jamais remise, Steam pas même regardé.
        std::fs::write(&config, VRAI).unwrap();
        let mut regarde = false;
        assert_eq!(passe(&steam, &etat, &mut || { regarde = true; false }), Ok(Some("fait")));
        assert!(!regarde && std::fs::read_to_string(&config).unwrap() == VRAI);
        // Un second compte : lui seul est écrit.
        let autre = steam.join("userdata/87654321/config/localconfig.vdf");
        std::fs::create_dir_all(autre.parent().unwrap()).unwrap();
        std::fs::write(&autre, VRAI).unwrap();
        assert_eq!(passe(&steam, &etat, &mut || false), Ok(Some("écrit")));
        assert_eq!(option(&std::fs::read_to_string(&autre).unwrap()).as_deref(), Some(LANCEMENT));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), VRAI);
        // Illisible : rien n'est écrit ni noté.
        std::fs::remove_file(&etat).unwrap();
        std::fs::write(&config, "\"UserLocalConfigStore\"\n{\n").unwrap();
        assert!(passe(&steam, &etat, &mut || false).is_err());
        assert!(!etat.exists());
        let _ = std::fs::remove_dir_all(d);
    }
}
