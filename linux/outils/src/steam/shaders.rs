//! grenos-steam-shaders — Steam ne compile plus des heures les shaders
//! Vulkan d'un jeu avant de le lancer (28 novembre, en Rust le 9 décembre).
//!
//! Grenofar, BeamNG.drive (Linux natif, Vulkan), « Launching BeamNG.drive —
//! Processing Vulkan shaders (0%) », puis : « le truc vulkan aussi long et
//! énergivore n'était pas sur Windows ».
//!
//! CE QUI A ÉTÉ VU SUR SON PC : après la mise à jour du jeu, Steam rejouait
//! 1,8 million de pipelines (fossilize_replay, 15 fils à 90 %, 10 Go de RAM)
//! à CHAQUE lancement. Steam › Paramètres › Pré-cache des shaders, coupé,
//! écrit dans config.vdf › ShaderCacheManager : DisableShaderCache "1" et
//! EnableShaderBackgroundProcessing "0" (noms lus dans steamclient.so).
//! Prouvé chez lui : BeamNG part sans l'étape, 0 fossilize.
//!
//! Steam FERMÉ seulement : il garde config.vdf en mémoire. UNE FOIS : noté
//! dans ~/.local/state/grenos/steam-shaders. Si la personne rallume le
//! pré-cache dans Steam, on n'y touche plus jamais.
//!
//! ```text
//! grenos-steam-shaders             à l'ouverture de session : une passe
//!                                  tout de suite, puis toutes les 10 s
//!                                  tant que ce n'est pas fait
//! grenos-steam-shaders --une-fois  une passe, puis s'arrête
//! ```

use super::{chemin, ecrire, garder_l_original, lire, lire_vdf, Chemin};
use std::path::Path;

pub const CONFIG: &str = "config/config.vdf";
pub const ETAT: &str = ".local/state/grenos/steam-shaders";
const VOULU: [(&str, &str); 2] = [("DisableShaderCache", "1"), ("EnableShaderBackgroundProcessing", "0")];

pub fn steam_bloc() -> Chemin {
    chemin(&["installconfigstore", "software", "valve", "steam"])
}

pub fn bloc() -> Chemin {
    let mut c = steam_bloc();
    c.push("shadercachemanager".into());
    c
}

/// config.vdf avec le pré-cache des shaders coupé : (texte, changé ?).
/// Err si le fichier n'a pas la forme attendue : on n'y touche pas.
pub fn regler(texte: &str) -> Result<(String, bool), String> {
    let vdf = lire_vdf(texte)?;
    let (steam, b) = (steam_bloc(), bloc());
    let Some(place_steam) = vdf.blocs.get(&steam) else {
        return Err("pas de InstallConfigStore › Software › Valve › Steam".into());
    };
    let mut changements: Vec<(usize, usize, String)> = Vec::new();
    let mut manquent = Vec::new();
    for (nom, valeur) in VOULU {
        let mut c = b.clone();
        c.push(nom.to_lowercase());
        match vdf.valeurs.get(&c) {
            None => manquent.push((nom, valeur)),
            Some(&(d, f)) if &texte[d..f] != valeur => changements.push((d, f, valeur.to_string())),
            Some(_) => {}
        }
    }
    if !manquent.is_empty() {
        let (debut, ajout) = match vdf.blocs.get(&b) {
            // Après l'accolade ouvrante, à la tabulation de Steam.
            Some(&(debut, _)) => {
                let t = "\t".repeat(b.len());
                (debut, manquent.iter().map(|(n, v)| format!("\n{t}\"{n}\"\t\t\"{v}\"")).collect::<String>())
            }
            None => {
                let t = "\t".repeat(steam.len());
                let lignes: String = manquent.iter().map(|(n, v)| format!("\n{t}\t\"{n}\"\t\t\"{v}\"")).collect();
                (place_steam.0, format!("\n{t}\"ShaderCacheManager\"\n{t}{{{lignes}\n{t}}}"))
            }
        };
        changements.push((debut, debut, ajout));
    }
    changements.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    let change = !changements.is_empty();
    let mut nouveau = texte.to_string();
    for (d, f, n) in changements {
        nouveau.replace_range(d..f, &n);
    }
    Ok((nouveau, change))
}

/// Coupe le pré-cache si c'est à faire. Rend « fait » (noté avant), « écrit »,
/// « déjà » (Steam l'avait déjà coupé), ou None : rien de fait, à réessayer
/// (Steam jamais ouvert, ou ouvert). Err sur un config.vdf illisible.
pub fn passe(steam: &Path, etat: &Path, tourne: &mut dyn FnMut() -> bool) -> Result<Option<&'static str>, String> {
    if etat.exists() {
        return Ok(Some("fait"));
    }
    let config = steam.join(CONFIG);
    let Ok(texte) = lire(&config) else {
        return Ok(None); // Steam jamais ouvert : il crée config.vdf au premier lancement
    };
    let (nouveau, change) = regler(&texte).map_err(|e| format!("{} : {e}", config.display()))?;
    let noter = |t: &str| -> Result<(), String> {
        crate::commun::ecrire(etat, &format!("{t}\n"), 0o644).map_err(|e| e.to_string())
    };
    if !change {
        noter("déjà coupé dans Steam")?;
        return Ok(Some("déjà"));
    }
    if tourne() {
        return Ok(None);
    }
    garder_l_original(&config, &texte).map_err(|e| e.to_string())?;
    ecrire(&config, &nouveau).map_err(|e| e.to_string())?;
    noter("pré-cache et compilation en fond coupés")?;
    super::dire("steam shaders", "pré-cache des shaders et compilation Vulkan en fond coupés");
    Ok(Some("écrit"))
}

#[cfg(test)]
mod essais {
    use super::*;
    use crate::steam::essais::dossier;

    /// Extrait du config.vdf de Grenofar, le 28 novembre, tel que Steam
    /// l'écrit : une valeur sur plusieurs lignes, des \\ et des \" dedans.
    pub const VRAI: &str = "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\
\t\t\t\t\"AutoUpdateWindowEnabled\"\t\t\"0\"\n\t\t\t\t\"ipv6check_http_state\"\t\t\"good\"\n\
\t\t\t\t\"ShaderCacheManager\"\n\t\t\t\t{\n\t\t\t\t\t\"HasCurrentBucket\"\t\t\"1\"\n\
\t\t\t\t\t\"ProcessingQueue\"\t\t\"552990;284160;\"\n\t\t\t\t\t\"App\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"284160\"\n\t\t\t\t\t\t{\n\
\t\t\t\t\t\t\t\"ShaderCacheSize\"\t\t\"5687827778\"\n\t\t\t\t\t\t}\n\t\t\t\t\t}\n\
\t\t\t\t\t\"CommittedDepotManifests\"\n\t\t\t\t\t{\n\
\t\t\t\t\t\t\"284160\"\t\t\"1547454_6475200005299449441_5685669642_fozpipelinesv6\\\\steam_pipeline_cache.foz\"\n\
\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t\t\"ipv6check_udp_state\"\t\t\"good\"\n\t\t\t\t\"Tools\"\n\t\t\t\t{\n\t\t\t\t\t\"284160\"\n\t\t\t\t\t{\n\
\t\t\t\t\t\t\"SizeOnDisk\"\t\t\"0\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n\
\t\"SDL_GamepadBind\"\t\t\"03000000de280000ff11000001000000,Steam Virtual Gamepad,a:b0,\n\
030000005e040000120b000017050000,Xbox Series X Controller,a:b0,b:b1,\n\"\n\
\t\"WebStorage\"\n\t{\n\t\t\"continuously_render_store\"\t\t\"false\"\n\
\t\t\"DownloadsStoreRecentlyCompleted\"\t\t\"{\\\"version\\\":2,\\\"data\\\":[{\\\"appid\\\":228980}]}\"\n\t}\n}\n";

    const LIGNES: &str = "\t\t\t\t\t\"DisableShaderCache\"\t\t\"1\"\n\t\t\t\t\t\"EnableShaderBackgroundProcessing\"\t\t\"0\"\n";

    fn valeur(texte: &str, nom: &str) -> Option<String> {
        let v = lire_vdf(texte).unwrap();
        let mut c = bloc();
        c.push(nom.to_lowercase());
        v.valeurs.get(&c).map(|&(d, f)| texte[d..f].to_string())
    }

    #[test]
    fn la_lecture_du_format_de_steam() {
        let v = lire_vdf(VRAI).unwrap();
        assert!(v.blocs.contains_key(&steam_bloc()) && v.blocs.contains_key(&bloc()));
        assert_eq!(valeur(VRAI, "ProcessingQueue").as_deref(), Some("552990;284160;"));
        assert_eq!(valeur(VRAI, "processingqueue").as_deref(), Some("552990;284160;"));
        assert!(v.valeurs.contains_key(&chemin(&["installconfigstore", "sdl_gamepadbind"])));
        assert!(v.blocs.contains_key(&chemin(&["installconfigstore", "webstorage"])));
        assert_eq!(valeur(VRAI, "DisableShaderCache"), None);
    }

    #[test]
    fn le_reglage_a_sa_place_et_rien_d_autre() {
        let (nouveau, change) = regler(VRAI).unwrap();
        assert!(change && valeur(&nouveau, "DisableShaderCache").as_deref() == Some("1"));
        assert_eq!(valeur(&nouveau, "EnableShaderBackgroundProcessing").as_deref(), Some("0"));
        assert!(nouveau.contains(&format!("\"ShaderCacheManager\"\n\t\t\t\t{{\n{LIGNES}\t\t\t\t\t\"HasCurrentBucket\"")));
        assert_eq!(nouveau.replacen(LIGNES, "", 1), VRAI, "rien d'autre ne bouge");
        assert_eq!(regler(&nouveau).unwrap(), (nouveau.clone(), false));
    }

    #[test]
    fn une_valeur_deja_la_changee_pas_doublee() {
        let allume = VRAI.replace("\"HasCurrentBucket\"\t\t\"1\"\n", "\"HasCurrentBucket\"\t\t\"1\"\n\t\t\t\t\t\"enableshaderbackgroundprocessing\"\t\t\"1\"\n");
        let (regle, change) = regler(&allume).unwrap();
        assert!(change && valeur(&regle, "EnableShaderBackgroundProcessing").as_deref() == Some("0"));
        assert_eq!(regle.to_lowercase().matches("\"enableshaderbackgroundprocessing\"").count(), 1);
        assert_eq!(valeur(&regle, "DisableShaderCache").as_deref(), Some("1"));
    }

    #[test]
    fn sans_bloc_shadercachemanager_il_est_cree() {
        let debut = VRAI.find("\t\t\t\t\"ShaderCacheManager\"").unwrap();
        let fin = VRAI.find("\t\t\t\t\"ipv6check_udp_state\"").unwrap();
        let sans = format!("{}{}", &VRAI[..debut], &VRAI[fin..]);
        let (cree, change) = regler(&sans).unwrap();
        assert!(change && valeur(&cree, "DisableShaderCache").as_deref() == Some("1"));
        assert!(cree.contains("\t\t\t{\n\t\t\t\t\"ShaderCacheManager\"\n\t\t\t\t{\n\t\t\t\t\t\"DisableShaderCache\""), "{cree}");
        let ailleurs = VRAI.replace("\t\"WebStorage\"\n\t{\n", "\t\"WebStorage\"\n\t{\n\t\t\"ShaderCacheManager\"\n\t\t{\n\t\t\t\"DisableShaderCache\"\t\t\"1\"\n\t\t}\n");
        assert!(regler(&ailleurs).unwrap().1, "hors de Software › Valve › Steam ne compte pas");
    }

    #[test]
    fn un_fichier_illisible_est_refuse() {
        let sans_guillemets = VRAI.replace("\"AutoUpdateWindowEnabled\"", "AutoUpdateWindowEnabled");
        let en_trop = format!("{VRAI}}}\n");
        for mauvais in ["", "\"autre\"\n{\n}\n", "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n", &sans_guillemets, &en_trop] {
            assert!(regler(mauvais).is_err(), "{mauvais:?}");
        }
    }

    #[test]
    fn une_passe_complete() {
        let d = dossier("shaders");
        let (steam, etat) = (d.join("Steam"), d.join("etat/steam-shaders"));
        let config = steam.join(CONFIG);
        assert_eq!(passe(&steam, &etat, &mut || false), Ok(None));
        assert!(!etat.exists(), "Steam jamais ouvert : rien n'est noté");
        std::fs::create_dir_all(steam.join("config")).unwrap();
        std::fs::write(&config, VRAI).unwrap();
        assert_eq!(passe(&steam, &etat, &mut || true), Ok(None));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), VRAI, "Steam ouvert : rien n'est écrit");
        assert_eq!(passe(&steam, &etat, &mut || false), Ok(Some("écrit")));
        assert_eq!(valeur(&std::fs::read_to_string(&config).unwrap(), "DisableShaderCache").as_deref(), Some("1"));
        assert_eq!(std::fs::read_to_string(d.join("Steam/config/config.vdf.avant-grenos")).unwrap(), VRAI);
        assert!(etat.exists());
        // La personne rallume le pré-cache : jamais recoupé.
        let rallume = VRAI.replace("\"HasCurrentBucket\"\t\t\"1\"\n", "\"HasCurrentBucket\"\t\t\"1\"\n\t\t\t\t\t\"DisableShaderCache\"\t\t\"0\"\n");
        std::fs::write(&config, &rallume).unwrap();
        assert_eq!(passe(&steam, &etat, &mut || false), Ok(Some("fait")));
        assert_eq!(std::fs::read_to_string(&config).unwrap(), rallume);
        // Déjà coupé dans Steam : noté, rien d'écrit, Steam pas même regardé.
        std::fs::remove_file(&etat).unwrap();
        std::fs::remove_file(d.join("Steam/config/config.vdf.avant-grenos")).unwrap();
        let (nouveau, _) = regler(VRAI).unwrap();
        std::fs::write(&config, &nouveau).unwrap();
        let mut regarde = false;
        assert_eq!(passe(&steam, &etat, &mut || { regarde = true; false }), Ok(Some("déjà")));
        assert!(!regarde && etat.exists() && !d.join("Steam/config/config.vdf.avant-grenos").exists());
        // Illisible : rien n'est écrit ni noté.
        std::fs::remove_file(&etat).unwrap();
        std::fs::write(&config, "\"InstallConfigStore\"\n{\n").unwrap();
        assert!(passe(&steam, &etat, &mut || false).is_err());
        assert!(!etat.exists());
        let _ = std::fs::remove_dir_all(d);
    }
}
