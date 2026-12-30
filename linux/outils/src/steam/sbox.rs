//! L'éditeur de s&box s'ouvre en version Linux (30 décembre).
//!
//! La fiche Steam « s&box editor » (2129370) ne contient que
//! `sbox-editor.exe`, un petit lanceur Windows : ouvert avec Proton, il
//! cherche `sbox-dev.exe`, absent de s&box en version Linux (590830), et rien
//! ne s'ouvre. Le vrai éditeur Linux, `sbox-dev`, est dans le dossier de s&box.
//!
//! DEUX MORCEAUX :
//! * LANCEMENT, l'option de lancement posée sur la fiche 2129370 (comme pour
//!   BeamNG.drive, voir sans_conteneur.rs) : « Jouer » ouvre `sbox-dev`, hors
//!   du conteneur de Steam. Dedans, libpcre2-16 manque et l'éditeur s'arrête
//!   sur « Failed to load native library 'libtoolframework2.so' » ;
//! * ce dont /usr/bin/grenos-sbox-editeur a besoin (linux/natif,
//!   src/bin/sbox.rs) : où est s&box, la mémoire libre, le projet à ouvrir.
//!
//! Le menu, GrenLaunch, un double-clic sur un .sbproj et « Jouer » dans Steam
//! passent donc tous par la même option. Aucun fichier de s&box n'est modifié.

use super::{bibliotheques, lire, sans_conteneur};
use std::path::{Path, PathBuf};

/// La fiche « s&box editor », et s&box lui-même.
pub const EDITEUR: &str = "2129370";
pub const JEU: &str = "590830";
pub const ETAT: &str = ".local/state/grenos/steam-sbox-editeur";
/// Le dossier que le Flatpak de Steam voit comme le sien.
pub const FLATPAK: &str = ".var/app/com.valvesoftware.Steam";
/// Le projet à ouvrir, laissé par grenos-sbox-editeur pour LANCEMENT. Un
/// fichier et non un argument : Steam recolle les arguments en une ligne, et
/// le dossier des projets s'appelle « s&box projects ».
pub const PROJET: &str = ".var/app/com.valvesoftware.Steam/.cache/grenos-sbox-projet";
/// Ce que l'éditeur a pris au plus fort, chez Grenofar.
pub const MEMOIRE_KO: u64 = 5 * 1024 * 1024;

/// Cherche sbox-dev dans toutes les bibliothèques de Steam et le lance depuis
/// son dossier, avec les arguments de la fiche et le projet déposé il y a
/// moins de 15 minutes. s&box absent : Steam lance comme d'habitude.
pub const LANCEMENT: &str = "sh -c '\
v=\"${STEAM_COMPAT_CLIENT_INSTALL_PATH:-$XDG_DATA_HOME/Steam}/steamapps/libraryfolders.vdf\"; d=; \
if [ -r \"$v\" ]; then while IFS= read -r l; do case \"$l\" in *\\\"path\\\"*) \
l=${l%\\\"*}; l=${l##*\\\"}/steamapps/common/sbox; \
[ -z \"$d\" ] && [ -x \"$l/sbox-dev\" ] && d=$l;; esac; done < \"$v\"; fi; \
[ -n \"$d\" ] || exec \"$@\"; \
while [ $# -gt 0 ]; do case \"$1\" in */sbox-editor.exe) shift; break;; esac; shift; done; \
p=${XDG_CACHE_HOME:-$HOME/.cache}/grenos-sbox-projet; \
if [ -n \"$(find \"$p\" -mmin -15 2>/dev/null)\" ]; then \
j=$(cat \"$p\"); [ -f \"$j\" ] && set -- -project \"$j\" \"$@\"; fi; rm -f \"$p\"; \
cd \"$d\" && exec env -u LD_AUDIT -u LD_PRELOAD -u LD_LIBRARY_PATH \
-u ENABLE_VK_LAYER_VALVE_steam_overlay_1 SteamAppId=590830 SteamGameId=590830 \
./sbox-dev \"$@\"' grenos %command%";

/// Pose LANCEMENT pour chaque compte, Steam fermé : voir sans_conteneur.
pub fn passe(steam: &Path, etat: &Path, tourne: &mut dyn FnMut() -> bool) -> Result<Option<&'static str>, String> {
    sans_conteneur::passe_jeu(steam, etat, EDITEUR, LANCEMENT, "l'éditeur de s&box s'ouvre en version Linux", tourne)
}

// ---- Où est s&box ---------------------------------------------------------------

#[derive(Debug, PartialEq)]
pub enum Sbox {
    /// Le dossier qui contient sbox-dev.
    Linux(PathBuf),
    /// Installé, mais en version Windows (Proton forcé dans Steam).
    Windows,
    Absent,
}

fn listes(steam: &Path) -> Vec<PathBuf> {
    let mut v = vec![steam.to_path_buf()];
    let texte = lire(&steam.join(bibliotheques::LISTES[0])).unwrap_or_default();
    for c in bibliotheques::chemins(&texte).into_iter().map(PathBuf::from) {
        if !v.contains(&c) {
            v.push(c);
        }
    }
    v
}

pub fn trouver(steam: &Path) -> Sbox {
    let mut windows = false;
    for b in listes(steam) {
        let d = b.join("steamapps/common/sbox");
        if d.join("sbox-dev").is_file() {
            return Sbox::Linux(d);
        }
        windows |= d.join("sbox-dev.exe").is_file();
    }
    if windows { Sbox::Windows } else { Sbox::Absent }
}

/// La fiche « s&box editor » est-elle installée ? Sans elle, Steam n'a rien
/// à lancer.
pub fn fiche_installee(steam: &Path) -> bool {
    listes(steam).iter().any(|b| b.join(format!("steamapps/appmanifest_{EDITEUR}.acf")).is_file())
}

/// Pour le menu : l'heure de sbox-dev, None sans s&box. Elle change quand
/// s&box s'installe, se met à jour ou s'en va.
pub fn empreinte() -> Option<std::time::SystemTime> {
    match trouver(&super::maison().join(super::STEAM)) {
        Sbox::Linux(d) => std::fs::metadata(d.join("sbox-dev")).and_then(|m| m.modified()).ok(),
        _ => None,
    }
}

// ---- Ce qui tourne ----------------------------------------------------------------

/// Les programmes de l'éditeur. Sans projet, sbox-dev devient aussitôt
/// sbox-launcher, sa fenêtre d'accueil (« Welcome to the s&box editor ») :
/// même processus, autre nom (vu le 30 décembre).
pub const PROGRAMMES: [&str; 2] = ["sbox-dev", "sbox-launcher"];

/// L'éditeur est-il ouvert ? (Les programmes d'un Flatpak se voient d'ici.)
pub fn ouvert(proc: &Path) -> bool {
    std::fs::read_dir(proc).map(|d| {
        d.flatten().any(|e| lire(&e.path().join("comm")).is_ok_and(|c| PROGRAMMES.contains(&c.trim_end())))
    }).unwrap_or(false)
}

/// Le titre des deux fenêtres principales finit ainsi : « Welcome to the s&box
/// editor » et « sandbox - s&box editor ».
pub const TITRE: &str = "s&box editor";

/// Une fenêtre de l'éditeur ? L'accueil a sa classe (« sbox-launcher »), mais
/// un projet ouvert a celle du jeu, « sbox » : seul le titre les distingue
/// (vu le 30 décembre). Une fenêtre sans titre est un panneau de l'éditeur.
pub fn fenetre_de_l_editeur(classe: &str, titre: &str) -> bool {
    let titre = titre.trim();
    PROGRAMMES.iter().any(|p| classe.eq_ignore_ascii_case(p))
        || (classe.eq_ignore_ascii_case("sbox") && (titre.is_empty() || titre.ends_with(TITRE)))
}

/// MemAvailable de /proc/meminfo, en Ko.
pub fn memoire_libre(meminfo: &str) -> Option<u64> {
    meminfo.lines().find_map(|l| l.strip_prefix("MemAvailable:"))?.split_whitespace().next()?.parse().ok()
}

/// Ce que le journal de l'éditeur dit d'un arrêt au démarrage.
pub fn raison(journal: &str) -> Option<String> {
    let ligne = journal.lines().rev().find(|l| l.contains("Failed to load native library"))
        .or_else(|| journal.lines().rev().find(|l| l.contains("Exception") || l.contains("Fatal")))?;
    // « date heure<tab>[partie] message » : seul le message parle.
    let message = ligne.split_once("] ").map(|(_, m)| m).unwrap_or(ligne);
    Some(message.trim().chars().take(200).collect())
}

// ---- Le projet --------------------------------------------------------------------

pub fn est_un_projet(chemin: &Path) -> bool {
    chemin.extension().is_some_and(|e| e.eq_ignore_ascii_case("sbproj"))
}

/// Les dossiers où Steam peut lire ET écrire, d'après `flatpak info
/// --show-permissions`. `xdg` donne la place d'un dossier (« DOCUMENTS »).
pub fn dossiers_visibles(permissions: &str, maison: &Path, xdg: &dyn Fn(&str) -> Option<PathBuf>) -> Vec<PathBuf> {
    let mut v = vec![maison.join(FLATPAK)];
    let ligne = permissions.lines().find_map(|l| l.strip_prefix("filesystems=")).unwrap_or_default();
    for f in ligne.split(';').map(str::trim).filter(|f| !f.is_empty() && !f.starts_with('!') && !f.ends_with(":ro")) {
        let f = f.trim_end_matches(":rw").trim_end_matches(":create");
        if f == "host" {
            v.push("/".into());
        } else if f == "home" || f == "~" {
            v.push(maison.to_path_buf());
        } else if let Some(r) = f.strip_prefix("~/") {
            v.push(maison.join(r));
        } else if f.starts_with('/') {
            v.push(f.into());
        } else if let Some(r) = f.strip_prefix("xdg-") {
            let (nom, suite) = r.split_once('/').unwrap_or((r, ""));
            let nom = if nom == "public-share" { "PUBLICSHARE".to_string() } else { nom.to_uppercase() };
            if ["DESKTOP", "DOCUMENTS", "DOWNLOAD", "MUSIC", "PICTURES", "PUBLICSHARE", "TEMPLATES", "VIDEOS"].contains(&nom.as_str()) {
                v.extend(xdg(&nom).map(|d| if suite.is_empty() { d } else { d.join(suite) }));
            }
        }
    }
    v
}

/// Steam voit-il ce fichier ? Les liens sont suivis des deux côtés.
pub fn visible(projet: &Path, dossiers: &[PathBuf]) -> bool {
    let vrai = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let projet = vrai(projet);
    dossiers.iter().any(|d| projet.starts_with(vrai(d)))
}

/// Laisse le projet à LANCEMENT, ou retire celui d'avant.
pub fn deposer(fichier: &Path, projet: Option<&Path>) -> std::io::Result<()> {
    match projet {
        Some(p) => {
            if let Some(d) = fichier.parent() {
                std::fs::create_dir_all(d)?;
            }
            super::ecrire(fichier, &p.to_string_lossy())
        }
        None => match std::fs::remove_file(fichier) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

#[cfg(test)]
mod essais {
    use super::*;
    use crate::steam::essais::dossier;
    use crate::steam::{chemin, lire_vdf};
    use std::process::Command;

    const COMPTE: &str = "\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\
\t\t\t\t\"apps\"\n\t\t\t\t{\n\t\t\t\t\t\"2129370\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"1798628935\"\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";

    /// Écrit par un `sh` à part : voir sans_conteneur (ETXTBSY).
    fn executable(chemin: &Path, contenu: &str) {
        use std::io::Write;
        std::fs::create_dir_all(chemin.parent().unwrap()).unwrap();
        let mut sh = Command::new("sh").args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"]).arg(chemin)
            .stdin(std::process::Stdio::piped()).spawn().unwrap();
        sh.stdin.take().unwrap().write_all(contenu.as_bytes()).unwrap();
        assert!(sh.wait().unwrap().success());
    }

    fn vdf(bibliotheques: &[&Path]) -> String {
        let mut t = String::from("\"libraryfolders\"\n{\n");
        for (i, b) in bibliotheques.iter().enumerate() {
            t += &format!("\t\"{i}\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t\t\"label\"\t\t\"\"\n\t\t\"apps\"\n\t\t{{\n\t\t\t\"590830\"\t\t\"1\"\n\t\t}}\n\t}}\n", b.display());
        }
        t + "}\n"
    }

    /// Un Steam et une seconde bibliothèque, s&box dans la seconde.
    fn faux_steam(nom: &str) -> (PathBuf, PathBuf, PathBuf) {
        let d = dossier(nom);
        let (steam, autre) = (d.join("Steam"), d.join("Ma Bibliothèque"));
        std::fs::create_dir_all(steam.join("steamapps")).unwrap();
        std::fs::create_dir_all(autre.join("steamapps/common")).unwrap();
        std::fs::write(steam.join("steamapps/libraryfolders.vdf"), vdf(&[&steam, &autre])).unwrap();
        (d, steam, autre)
    }

    /// Ce que fait Steam de l'option : %command% remplacé, puis sh -c.
    fn jouer(d: &Path, steam: &Path, suite: &str) -> String {
        let commande = format!("'{}/chaine' SteamLaunch AppId=2129370 -- '/s/SteamLinuxRuntime_4'/_v2-entry-point --verb=waitforexitandrun -- '/s/Proton 11/proton' waitforexitandrun '/s/common/sbox-editor/sbox-editor.exe'{suite}", d.display());
        let o = Command::new("sh").arg("-c").arg(LANCEMENT.replace("%command%", &commande)).current_dir(d)
            .env("STEAM_COMPAT_CLIENT_INSTALL_PATH", steam).env("XDG_CACHE_HOME", d.join("cache"))
            .env("LD_AUDIT", "/nulle/part/libshared-library-guard.so").env("LD_PRELOAD", "").env("LD_LIBRARY_PATH", "/nulle/part")
            .env("SteamAppId", "2129370").env("SteamGameId", "2129370").output().unwrap();
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    #[test]
    fn jouer_ouvre_la_version_linux() {
        let (d, steam, autre) = faux_steam("sbox-lancement");
        executable(&d.join("chaine"), "#!/bin/sh\necho \"STEAM|$#\"\n");
        // s&box absent : la commande de Steam, entière.
        assert_eq!(jouer(&d, &steam, ""), "STEAM|9");
        let sbox = autre.join("steamapps/common/sbox");
        executable(&sbox.join("sbox-dev"), "#!/bin/sh\nprintf 'LINUX|%s|%s|%s|' \"$(pwd)\" \"$SteamAppId\" \"$SteamGameId\"\nprintf '%s|' \"${LD_AUDIT-absent}\" \"${LD_PRELOAD-absent}\" \"${LD_LIBRARY_PATH-absent}\"\nprintf '<%s>' \"$@\"\n");
        let tete = format!("LINUX|{}|590830|590830|absent|absent|absent|", sbox.display());
        assert_eq!(jouer(&d, &steam, ""), format!("{tete}<>"), "sans argument");
        assert_eq!(jouer(&d, &steam, " -novid 'a b'"), format!("{tete}<-novid><a b>"));
        // Un projet déposé : ouvert une fois, espaces, & et apostrophe compris.
        let projet = d.join("s&box projects/l'essai de lea/jeu.sbproj");
        std::fs::create_dir_all(projet.parent().unwrap()).unwrap();
        std::fs::write(&projet, "{}").unwrap();
        let depot = d.join("cache/grenos-sbox-projet");
        deposer(&depot, Some(&projet)).unwrap();
        assert_eq!(jouer(&d, &steam, " -novid"), format!("{tete}<-project><{}><-novid>", projet.display()));
        assert!(!depot.exists());
        assert_eq!(jouer(&d, &steam, ""), format!("{tete}<>"));
        // Trop vieux, ou parti entre-temps : l'éditeur seul.
        deposer(&depot, Some(&projet)).unwrap();
        assert!(Command::new("touch").args(["-d", "20 minutes ago"]).arg(&depot).status().unwrap().success());
        assert_eq!(jouer(&d, &steam, ""), format!("{tete}<>"));
        assert!(!depot.exists());
        deposer(&depot, Some(&d.join("parti.sbproj"))).unwrap();
        assert_eq!(jouer(&d, &steam, ""), format!("{tete}<>"));
        deposer(&depot, Some(&projet)).unwrap();
        deposer(&depot, None).unwrap();
        deposer(&depot, None).unwrap();
        assert!(!depot.exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn l_option_se_pose_une_fois() {
        let d = dossier("sbox-option");
        let (steam, etat) = (d.join("Steam"), d.join("etat"));
        let config = steam.join("userdata/12345678/config/localconfig.vdf");
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(&config, COMPTE).unwrap();
        assert_eq!(passe(&steam, &etat, &mut || true), Ok(None), "Steam ouvert : rien");
        assert_eq!(std::fs::read_to_string(&config).unwrap(), COMPTE);
        assert_eq!(passe(&steam, &etat, &mut || false), Ok(Some("écrit")));
        let ecrit = std::fs::read_to_string(&config).unwrap();
        let v = lire_vdf(&ecrit).unwrap();
        let (a, b) = v.valeurs[&chemin(&["userlocalconfigstore", "software", "valve", "steam", "apps", EDITEUR, "launchoptions"])];
        assert_eq!(sans_conteneur::lire_valeur(&ecrit[a..b]), LANCEMENT, "se relit à l'identique");
        // BeamNG et l'éditeur, dans le même fichier.
        assert_eq!(sans_conteneur::passe(&steam, &d.join("beamng"), &mut || false), Ok(Some("écrit")));
        assert_eq!(passe(&steam, &etat, &mut || false), Ok(Some("fait")));
        assert!(lire_vdf(&std::fs::read_to_string(&config).unwrap()).is_ok());
        // Le choix de la personne reste.
        let sien = COMPTE.replace("\"LastPlayed\"", "\"LaunchOptions\"\t\t\"-novid\"\n\t\t\t\t\t\t\"LastPlayed\"");
        assert_eq!(sans_conteneur::regler_jeu(&sien, EDITEUR, LANCEMENT).unwrap(), (sien.clone(), false));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn ou_est_sbox() {
        let (d, steam, autre) = faux_steam("sbox-trouver");
        assert_eq!(trouver(&d.join("rien")), Sbox::Absent);
        assert_eq!(trouver(&steam), Sbox::Absent);
        assert!(!fiche_installee(&steam));
        let sbox = autre.join("steamapps/common/sbox");
        executable(&sbox.join("sbox-dev.exe"), "");
        assert_eq!(trouver(&steam), Sbox::Windows);
        executable(&sbox.join("sbox-dev"), "");
        assert_eq!(trouver(&steam), Sbox::Linux(sbox));
        std::fs::write(autre.join("steamapps/appmanifest_2129370.acf"), "").unwrap();
        assert!(fiche_installee(&steam));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn ce_que_steam_voit() {
        let maison = Path::new("/home/lea");
        let xdg = |n: &str| (n == "DOCUMENTS").then(|| PathBuf::from("/home/lea/Documents"));
        let ligne = "[Context]\nshared=network;ipc;\nfilesystems=xdg-config/MangoHud:ro;/mnt/jeux;xdg-music:ro;xdg-run/app/x:create;/run/udev:ro;/media;!/mnt/non;\n";
        let v = dossiers_visibles(ligne, maison, &xdg);
        assert_eq!(v, ["/home/lea/.var/app/com.valvesoftware.Steam", "/mnt/jeux", "/media"].map(PathBuf::from));
        assert!(visible(Path::new("/home/lea/.var/app/com.valvesoftware.Steam/s&box projects/a.sbproj"), &v));
        assert!(visible(Path::new("/media/lea/cle/a.sbproj"), &v));
        for non in ["/home/lea/Documents/a.sbproj", "/home/lea/Bureau/a.sbproj", "/mnt/jeux2/a.sbproj"] {
            assert!(!visible(Path::new(non), &v), "{non}");
        }
        assert!(visible(Path::new("/home/lea/Documents/a.sbproj"), &dossiers_visibles("filesystems=xdg-documents;", maison, &xdg)));
        assert!(visible(Path::new("/home/lea/Documents/a.sbproj"), &dossiers_visibles("filesystems=home;", maison, &xdg)));
        assert!(!visible(Path::new("/home/lea/Documents/a.sbproj"), &dossiers_visibles("", maison, &xdg)));
    }

    #[test]
    fn les_petites_lectures() {
        assert_eq!(memoire_libre("MemTotal:       16000000 kB\nMemAvailable:    6291456 kB\n"), Some(6291456));
        assert_eq!(memoire_libre(""), None);
        assert!(est_un_projet(Path::new("/a/b.sbproj")) && est_un_projet(Path::new("B.SBPROJ")) && !est_un_projet(Path::new("b.json")));
        let journal = "2026/12/30 11:52:00.1\t[Generic] Hammer is unavailable.\t\n2026/12/30 11:52:01.2\t[engine/Engine] Failed to load native library 'libtoolframework2.so'\t\n2026/12/30 11:52:01.3\t[Generic] System.Exception: autre\t\n";
        assert_eq!(raison(journal).as_deref(), Some("Failed to load native library 'libtoolframework2.so'"));
        assert_eq!(raison("2026/12/30 11:52:00.1\t[Generic] Hammer is unavailable.\t\n"), None);
        let d = dossier("sbox-proc");
        std::fs::create_dir_all(d.join("40")).unwrap();
        assert!(!ouvert(&d));
        // « sbox » est le jeu, pas l'éditeur.
        for (nom, attendu) in [("steam", false), ("sbox", false), ("sbox-dev", true), ("sbox-launcher", true)] {
            std::fs::write(d.join("40/comm"), format!("{nom}\n")).unwrap();
            assert_eq!(ouvert(&d), attendu, "{nom}");
        }
        let _ = std::fs::remove_dir_all(d);
    }
}
