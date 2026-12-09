//! grenos-steam-bibliotheques — une partition pour grenOS devient une
//! bibliothèque Steam, sans passer par Steam (27 novembre, en Rust le
//! 9 décembre).
//!
//! Grenofar a donné 1 To de son disque dur à grenOS (Réglages › Partitions,
//! « donner »), puis : « je peux pas ajouter de disque dans Steam ».
//! Paramètres › Stockage › « Add Drive » de Steam Flatpak ferme le menu, et
//! c'est tout. LE REMÈDE, prouvé chez lui : Steam fermé, une entrée de plus
//! dans steamapps/libraryfolders.vdf (et sa copie config/libraryfolders.vdf),
//! un dossier SteamLibrary portant libraryfolder.vdf (le même contentid).
//!
//! CE PROGRAMME, dans chaque session (grenos-veilleur) : toutes les dix
//! secondes, il cherche /mnt/*/SteamLibrary/libraryfolder.vdf appartenant à
//! la personne — ce que grenos-partitions prépare. Une bibliothèque pas
//! encore vue est ajoutée dès que Steam est fermé, UNE fois : notée dans
//! ~/.local/state/grenos/steam-bibliotheques, jamais remise si la personne
//! la retire de Steam.

use super::{ecrire, garder_l_original, lire};
use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub const LISTES: [&str; 2] = ["steamapps/libraryfolders.vdf", "config/libraryfolders.vdf"];
pub const ETAT: &str = ".local/state/grenos/steam-bibliotheques";

/// La valeur entre guillemets qui suit `"cle"` sur une ligne.
fn valeur_de(ligne: &str, cle: &str) -> Option<String> {
    let reste = ligne.trim_start().strip_prefix(&format!("\"{cle}\""))?;
    let reste = reste.trim_start().strip_prefix('"')?;
    let mut sortie = String::new();
    let mut c = reste.chars();
    while let Some(x) = c.next() {
        match x {
            '\\' => {
                let y = c.next()?;
                if y != '\\' {
                    sortie.push('\\');
                }
                sortie.push(y);
            }
            '"' => return Some(sortie),
            _ => sortie.push(x),
        }
    }
    None
}

/// Les bibliothèques d'un libraryfolders.vdf.
pub fn chemins(texte: &str) -> Vec<String> {
    texte.lines().filter_map(|l| valeur_de(l, "path")).collect()
}

/// Le contentid d'un libraryfolder.vdf, s'il y en a un.
pub fn contentid(texte: &str) -> Option<String> {
    texte.lines().find_map(|l| {
        let l = l.trim_start();
        let i = l.find("\"contentid\"")?;
        valeur_de(&l[i..], "contentid")
    }).filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()))
}

/// libraryfolders.vdf avec une bibliothèque de plus, au numéro suivant.
/// Err si le fichier n'a pas la forme attendue : on n'y touche pas.
pub fn ajouter(texte: &str, chemin: &str, ident: &str) -> Result<String, String> {
    let debut = texte.trim_start();
    if !debut.starts_with("\"libraryfolders\"") || !debut["\"libraryfolders\"".len()..].trim_start().starts_with('{') {
        return Err("pas un libraryfolders.vdf".into());
    }
    let net = texte.trim_end();
    if !net.ends_with('}') {
        return Err("libraryfolders.vdf sans fin".into());
    }
    let fin = net.len() - 1;
    let numeros: Vec<u64> = texte.lines().filter_map(|l| {
        let n = l.strip_prefix("\t\"")?.trim_end().strip_suffix('"')?;
        n.parse().ok()
    }).collect();
    let n = numeros.iter().max().map(|m| m + 1).unwrap_or(0);
    let entree = format!(
        "\t\"{n}\"\n\t{{\n\t\t\"path\"\t\t\"{chemin}\"\n\t\t\"label\"\t\t\"\"\n\t\t\"contentid\"\t\t\"{ident}\"\n\
         \t\t\"totalsize\"\t\t\"0\"\n\t\t\"update_clean_bytes_tally\"\t\t\"0\"\n\t\t\"time_last_update_verified\"\t\t\"0\"\n\
         \t\t\"apps\"\n\t\t{{\n\t\t}}\n\t}}\n"
    );
    Ok(format!("{}\n{entree}}}\n", texte[..fin].trim_end_matches('\n')))
}

/// Les SteamLibrary préparées par grenos-partitions, à la personne.
pub fn trouvees(racines: &[&Path], uid: u32) -> Vec<String> {
    let mut vues = Vec::new();
    for r in racines {
        for marque in super::sous_dossiers(r, "SteamLibrary/libraryfolder.vdf") {
            if std::fs::metadata(&marque).is_ok_and(|m| m.uid() == uid) {
                if let Some(d) = marque.parent() {
                    vues.push(d.to_string_lossy().into_owned());
                }
            }
        }
    }
    vues
}

/// Ajoute à Steam ce qui attend. Rend les bibliothèques ajoutées.
pub fn passe(steam: &Path, racines: &[&Path], etat: &Path, tourne: &mut dyn FnMut() -> bool, uid: u32) -> Vec<String> {
    let deja: HashSet<String> = lire(etat).map(|t| t.lines().filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default();
    let attente: Vec<String> = trouvees(racines, uid).into_iter().filter(|b| !deja.contains(b)).collect();
    if attente.is_empty() {
        return Vec::new();
    }
    let listes: Vec<PathBuf> = LISTES.iter().map(|l| steam.join(l)).collect();
    if !listes[0].exists() || tourne() {
        return Vec::new(); // Steam jamais ouvert (il crée sa liste au premier lancement), ou ouvert
    }
    let mut ajoutees = Vec::new();
    for b in attente {
        let Some(ident) = lire(&Path::new(&b).join("libraryfolder.vdf")).ok().and_then(|t| contentid(&t)) else { continue };
        let mut ecrit = false;
        for liste in listes.iter().filter(|l| l.exists()) {
            let Ok(texte) = lire(liste) else { continue };
            if chemins(&texte).contains(&b) {
                continue; // déjà là (ajoutée à la main, ou par Steam)
            }
            let nouveau = match ajouter(&texte, &b, &ident) {
                Ok(n) => n,
                Err(souci) => {
                    super::dire("steam bibliotheques", &format!("{} : {souci}, rien n'est écrit", liste.display()));
                    return ajoutees;
                }
            };
            if garder_l_original(liste, &texte).and_then(|_| ecrire(liste, &nouveau)).is_err() {
                return ajoutees;
            }
            ecrit = true;
        }
        if let Some(d) = etat.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(etat) {
            let _ = writeln!(f, "{b}");
        }
        if ecrit {
            super::dire("steam bibliotheques", &format!("{b} ajoutée aux bibliothèques de Steam"));
            ajoutees.push(b);
        }
    }
    ajoutees
}

#[cfg(test)]
mod essais {
    use super::*;
    use crate::steam::essais::dossier;

    /// Le libraryfolders.vdf de Grenofar, le 27 novembre, tel que Steam l'écrit.
    const VRAI: &str = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/home/lea/.var/app/com.valvesoftware.Steam/.local/share/Steam\"\n\
\t\t\"label\"\t\t\"\"\n\t\t\"contentid\"\t\t\"7706822057761421463\"\n\t\t\"totalsize\"\t\t\"0\"\n\
\t\t\"update_clean_bytes_tally\"\t\t\"2147650754\"\n\t\t\"time_last_update_verified\"\t\t\"1795539667\"\n\
\t\t\"apps\"\n\t\t{\n\t\t\t\"228980\"\t\t\"50450161\"\n\t\t\t\"767560\"\t\t\"6148358267\"\n\t\t}\n\t}\n}";
    const MARQUE: &str = "\"libraryfolder\"\n{\n\t\"contentid\"\t\t\"1044388530973101259\"\n\t\"label\"\t\t\"\"\n}\n";
    const ID: &str = "1044388530973101259";

    fn uid() -> u32 {
        // SAFETY: getuid ne fait que lire.
        unsafe { libc::getuid() }
    }

    #[test]
    fn le_format() {
        assert_eq!(chemins(VRAI), ["/home/lea/.var/app/com.valvesoftware.Steam/.local/share/Steam"]);
        assert_eq!(contentid(MARQUE).as_deref(), Some(ID));
        assert_eq!(contentid("\"libraryfolder\"\n{\n}\n"), None);
        let nouveau = ajouter(VRAI, "/mnt/Grenos-supdata/SteamLibrary", ID).unwrap();
        let mut attendu = chemins(VRAI);
        attendu.push("/mnt/Grenos-supdata/SteamLibrary".into());
        assert_eq!(chemins(&nouveau), attendu);
        assert!(nouveau.contains("\t\"1\"\n\t{\n\t\t\"path\"\t\t\"/mnt/Grenos-supdata/SteamLibrary\""));
        assert!(nouveau.starts_with(VRAI[..VRAI.trim_end().rfind('}').unwrap()].trim_end_matches('\n')) && nouveau.ends_with("\t}\n}\n"));
        assert!(nouveau.contains(&format!("\"contentid\"\t\t\"{ID}\"")) && nouveau.contains("\"apps\"\n\t\t{\n\t\t}"));
        let encore = ajouter(&nouveau, "/mnt/Autre/SteamLibrary", "5").unwrap();
        assert!(encore.contains("\t\"2\"\n") && chemins(&encore).len() == 3);
        for mauvais in ["", "\"autre\"\n{\n}", "\"libraryfolders\"\n{\n\t\"0\"\n"] {
            assert!(ajouter(mauvais, "/x", "1").is_err(), "{mauvais:?}");
        }
    }

    #[test]
    fn une_passe_complete() {
        let d = dossier("bibliotheques");
        let (mnt, steam, etat) = (d.join("mnt"), d.join("Steam"), d.join("etat/steam-bibliotheques"));
        let biblio = mnt.join("Grenos-supdata/SteamLibrary");
        std::fs::create_dir_all(&biblio).unwrap();
        std::fs::write(biblio.join("libraryfolder.vdf"), MARQUE).unwrap();
        std::fs::create_dir_all(mnt.join("Autre/SteamLibrary")).unwrap(); // sans marque
        let b = biblio.to_string_lossy().into_owned();
        let racines = [mnt.as_path()];
        assert_eq!(trouvees(&racines, uid()), [b.clone()]);
        assert!(trouvees(&racines, uid() + 1).is_empty(), "pas celle d'une autre personne");
        assert!(passe(&steam, &racines, &etat, &mut || false, uid()).is_empty());
        assert!(!etat.exists(), "Steam jamais ouvert : rien n'est noté");
        for l in LISTES {
            std::fs::create_dir_all(steam.join(l).parent().unwrap()).unwrap();
            std::fs::write(steam.join(l), VRAI).unwrap();
        }
        assert!(passe(&steam, &racines, &etat, &mut || true, uid()).is_empty());
        assert_eq!(std::fs::read_to_string(steam.join(LISTES[0])).unwrap(), VRAI, "Steam ouvert : rien n'est écrit");
        assert_eq!(passe(&steam, &racines, &etat, &mut || false, uid()), [b.clone()]);
        for l in LISTES {
            assert!(chemins(&std::fs::read_to_string(steam.join(l)).unwrap()).contains(&b));
            assert_eq!(std::fs::read_to_string(steam.join(format!("{l}.avant-grenos"))).unwrap(), VRAI);
        }
        assert_eq!(std::fs::read_to_string(&etat).unwrap(), format!("{b}\n"));
        assert!(passe(&steam, &racines, &etat, &mut || false, uid()).is_empty());
        assert_eq!(chemins(&std::fs::read_to_string(steam.join(LISTES[0])).unwrap()).iter().filter(|c| **c == b).count(), 1);
        // Retirée par la personne : jamais remise.
        for l in LISTES {
            std::fs::write(steam.join(l), VRAI).unwrap();
        }
        assert!(passe(&steam, &racines, &etat, &mut || false, uid()).is_empty());
        assert!(!chemins(&std::fs::read_to_string(steam.join(LISTES[0])).unwrap()).contains(&b));
        // Déjà dans Steam : notée, la liste n'est pas touchée.
        std::fs::remove_file(&etat).unwrap();
        let deja = ajouter(VRAI, &b, ID).unwrap();
        for l in LISTES {
            std::fs::write(steam.join(l), &deja).unwrap();
            std::fs::remove_file(steam.join(format!("{l}.avant-grenos"))).unwrap();
        }
        assert!(passe(&steam, &racines, &etat, &mut || false, uid()).is_empty());
        assert_eq!(std::fs::read_to_string(steam.join(LISTES[0])).unwrap(), deja);
        assert_eq!(std::fs::read_to_string(&etat).unwrap(), format!("{b}\n"));
        // Illisible : rien n'est écrit ni noté.
        std::fs::remove_file(&etat).unwrap();
        for l in LISTES {
            std::fs::write(steam.join(l), "\"libraryfolders\"\n{\n\t\"0\"\n").unwrap();
        }
        assert!(passe(&steam, &racines, &etat, &mut || false, uid()).is_empty());
        assert!(!etat.exists());
        let _ = std::fs::remove_dir_all(d);
    }
}
