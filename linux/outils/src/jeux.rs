//! Ce qu'il faut pour jouer, et où en est cette machine (porté de jeux.py le
//! 9 décembre). Trois questions : la carte sait-elle dessiner en 3D, ce
//! qu'il faut pour jouer est-il installé, et ce jeu-là tourne-t-il vraiment
//! sur Linux ? La troisième se dit franchement : quand un éditeur refuse
//! d'activer son anti-triche sur Linux, aucun réglage n'y change rien.

use crate::commun::maison;
use crate::materiel::{self, sortie_bornee};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

pub const ROBLOX: &str = "org.vinegarhq.Sober";
pub const HEROIC: &str = "com.heroicgameslauncher.hgl";
pub const EPIC_ROCKET: &str = "https://store.epicgames.com/p/rocket-league";
pub const GAMEMODERUN: &str = "/usr/games/gamemoderun";
/// La chaîne exacte du README de gamemode, à coller dans Steam.
pub const OPTION_STEAM: &str = "gamemoderun %command%";
pub const ROCKET: &str = "252950";
pub const PROTON: &str = "proton_experimental";
const FORTNITE: &str = "https://www.xbox.com/play/games/fortnite/BT5P2X999VH2";

/// Ce qui s'installe depuis la page Jeux (Flathub et Debian, comme GrenPlace).
pub fn outils() -> Value {
    json!([
        {"cle": "steam", "nom": "Steam", "note": "La boutique et la couche Proton, qui fait tourner les jeux Windows.", "source": "flatpak", "identifiant": "com.valvesoftware.Steam"},
        {"cle": "protonup", "nom": "ProtonUp-Qt", "note": "Installe les versions GE de Proton, qui font tourner ce que Proton officiel ne fait pas encore.", "source": "flatpak", "identifiant": "net.davidotek.pupgui2"},
        {"cle": "gamemode", "nom": "GameMode", "note": "Donne la priorité au jeu pendant qu'il tourne, et la rend au reste quand il se ferme.", "source": "apt", "identifiant": "gamemode"},
        {"cle": "mangohud", "nom": "MangoHud", "note": "Affiche les images par seconde et la charge du processeur par-dessus le jeu.", "source": "apt", "identifiant": "mangohud"},
    ])
}

/// Les jeux que Grenofar a nommés, avec ce qui est vrai de chacun (vérifié à
/// la source, au 24 septembre 2026).
pub fn jeux() -> Value {
    json!([
        {"cle": "rocket-league", "nom": "Rocket League", "etat": "marche",
         "note": "Fonctionne sur Linux depuis avril 2026 : Psyonix a activé la version Linux d'Easy Anti-Cheat, parties classées comprises. Mais le jeu n'est plus vendu sur Steam depuis 2020 — il y est resté seulement pour ceux qui l'avaient déjà. Aujourd'hui il est gratuit sur Epic, et c'est par là qu'on l'obtient.",
         "action": "steam", "adresse": "steam://store/252950", "epic": EPIC_ROCKET},
        // Prouvé le 22 décembre sur la RTX 5060 de Grenofar : le jeu tourne par le
        // lanceur Epic. En DirectX 12, il lui fallait le pilote 620 (le 580 fermait
        // le jeu au chargement) ; en mode Performance, le 580 suffisait.
        {"cle": "fortnite", "nom": "Fortnite", "etat": "marche",
         "note": "Se joue sur ton PC depuis décembre 2026 (bêta d'Epic), par le lanceur Epic officiel. Son anti-triche exige une machine verrouillée : Secure Boot, TPM 2.0 et IOMMU allumés dans le BIOS, son service, et des réglages de démarrage. grenOS pose le service et les réglages ; le BIOS, toi seul peux le faire.",
         "action": "epic-eac", "adresse": FORTNITE},
        {"cle": "roblox", "nom": "Roblox", "etat": "marche",
         "note": "Roblox n'a jamais fait de version Linux. Ce qui marche est Sober, du collectif VinegarHQ : ce n'est pas un émulateur ni une machine virtuelle, c'est Roblox porté sur Linux, et il se met à jour tout seul comme le reste. Deux choses à savoir avant de cliquer : il n'est pas édité par Roblox, et il veut une carte capable de Vulkan.",
         "action": "flatpak", "identifiant": ROBLOX, "adresse": "https://sober.vinegarhq.org"},
    ])
}

fn nuage_desktop() -> PathBuf {
    maison().join(".local/share/applications/grenos-fortnite.desktop")
}

/// Cette chose est-elle déjà là ?
pub fn installe(source: &str, identifiant: &str) -> bool {
    if source == "flatpak" {
        return Command::new("flatpak").args(["info", identifiant]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    }
    Command::new("dpkg-query").args(["-W", "-f=${Status}", identifiant]).stderr(Stdio::null()).output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).starts_with("install ok"))
}

/// La machine sait-elle dessiner en 3D ? Six secondes au plus : une machine
/// qui met plus n'a de toute façon pas de 3D utile.
pub fn vulkan() -> (bool, String) {
    match sortie_bornee("vulkaninfo", &["--summary"], Duration::from_secs(6)) {
        None => (false, "Vulkan n'a pas pu être interrogé.".into()),
        Some((false, _)) => (false, "Aucun pilote Vulkan : les jeux récents ne démarreront pas.".into()),
        Some((true, s)) => match s.lines().find(|l| l.contains("deviceName")) {
            Some(l) => (true, l.rsplit('=').next().unwrap_or("").trim().to_string()),
            None => (true, "Vulkan répond.".into()),
        },
    }
}

/// Le paquet du pilote signé qui connaît les cartes NVIDIA de ce PC, ou ""
/// (Kepler et avant). La règle est dans grenos-nvidia-variante.
pub fn variante_nvidia() -> String {
    sortie_bornee("/usr/lib/grenos/grenos-nvidia-variante", &["paquet"], Duration::from_secs(5))
        .map(|(_, s)| s.trim().to_string()).unwrap_or_else(|| "nvidia-driver-620-open".into())
}

/// Le pilote qu'il faudrait installer, s'il en manque un : (paquet, conseil).
pub fn pilote_propose() -> (String, String) {
    let (carte, pilote) = materiel::graphique();
    let tout = format!("{carte} {pilote}").to_lowercase();
    if tout.contains("nvidia") && !pilote.to_lowercase().contains("nvidia") {
        let paquet = variante_nvidia();
        if paquet.is_empty() {
            return (String::new(), "Ta carte NVIDIA est trop ancienne pour le pilote de NVIDIA : plus aucune de ses versions ne suit les noyaux d'aujourd'hui. Le pilote libre, déjà dans grenOS, est celui qui la fait marcher.".into());
        }
        return (paquet, "Le pilote libre fait marcher le bureau. Pour les jeux exigeants, le pilote officiel de NVIDIA gère la carte entièrement, des GTX 750 et GT 1030 aux RTX 50. Il arrive déjà signé : il passe le Secure Boot sans rien à taper. Il s'installe sur grenOS installé sur le disque et demande de redémarrer.".into());
    }
    if tout.contains("amd") || tout.contains("radeon") {
        return (String::new(), "Le pilote libre d'AMD fait tourner les jeux sans rien installer.".into());
    }
    if tout.contains("intel") {
        return (String::new(), "Le pilote libre d'Intel fait tourner les jeux sans rien installer.".into());
    }
    (String::new(), String::new())
}

pub fn machine_virtuelle() -> String {
    materiel::machine_virtuelle()
}

/// Pose Fortnite en nuage comme une application ordinaire (un Chromium sans
/// barre d'adresse : le service de Microsoft refuse Firefox). Rendu : "" ou
/// ce qu'il faut installer d'abord.
pub fn poser_fortnite() -> String {
    let navigateur = ["chromium", "chromium-browser", "google-chrome"].into_iter()
        .find(|c| Command::new("which").arg(c).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()));
    let Some(navigateur) = navigateur else { return "chromium".into() };
    let contenu = format!("[Desktop Entry]\nType=Application\nName=Fortnite\nComment=Fortnite en nuage, par Xbox Cloud Gaming\nExec={navigateur} --app={FORTNITE} --start-maximized\nIcon=grenos-nuage\nTerminal=false\nCategories=Game;\nStartupWMClass=Chromium\n");
    let _ = crate::commun::ecrire(nuage_desktop(), &contenu, 0o755);
    let bureau = maison().join("Bureau");
    if bureau.is_dir() {
        let _ = crate::commun::ecrire(bureau.join("grenos-fortnite.desktop"), &contenu, 0o755);
    }
    String::new()
}

/// Un Flatpak installé est un dossier : on lit, on ne lance pas.
pub fn flatpak_pose(identifiant: &str) -> bool {
    [PathBuf::from("/var/lib/flatpak/app"), maison().join(".local/share/flatpak/app")].iter().any(|r| r.join(identifiant).is_dir())
}

/// Le mode de rendu choisi pour Fortnite : performance, dx12 ou absent.
pub fn fortnite_mode() -> String {
    sortie_bornee("grenos-fortnite", &["etat"], Duration::from_secs(3)).map(|(_, s)| s.trim().to_string()).unwrap_or_default()
}

/// Le lanceur Epic officiel (paquet .deb d'Epic, installé depuis GrenPlace).
pub fn epic_pose() -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("EpicGamesLauncher").is_file()))
}

pub fn heroic_pose() -> bool {
    flatpak_pose(HEROIC)
}

pub fn roblox_pose() -> bool {
    flatpak_pose(ROBLOX)
}

pub fn gamemode_pose() -> bool {
    Path::new(GAMEMODERUN).exists()
}

/// La personne est-elle dans le groupe `gamemode` ? Sans lui, GameMode
/// répond et ne fait rien, en silence.
pub fn gamemode_arme() -> bool {
    // SAFETY: getgroups/getgrgid ne lisent que ; on copie le nom aussitôt.
    unsafe {
        let n = libc::getgroups(0, std::ptr::null_mut());
        if n < 0 {
            return false;
        }
        let mut groupes = vec![0 as libc::gid_t; n as usize];
        let n = libc::getgroups(n, groupes.as_mut_ptr());
        groupes.truncate(n.max(0) as usize);
        groupes.iter().any(|&g| {
            let p = libc::getgrgid(g);
            !p.is_null() && std::ffi::CStr::from_ptr((*p).gr_name).to_bytes() == b"gamemode"
        })
    }
}

const STEAM_RACINES: [&str; 3] = [".var/app/com.valvesoftware.Steam/.steam/steam", ".steam/steam", ".local/share/Steam"];

/// Où Steam range sa configuration sur cette machine, s'il y est.
pub fn steam_racine() -> Option<PathBuf> {
    STEAM_RACINES.iter().map(|r| maison().join(r)).find(|c| c.join("config").is_dir())
}

/// Steam réécrit config.vdf en se fermant : le modifier en marche ne sert à rien.
pub fn steam_tourne() -> bool {
    Command::new("pgrep").args(["-f", "steam"]).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Les bornes du bloc { … } qui suit `depart`, accolades imbriquées comprises.
fn bloc(texte: &str, depart: usize) -> Option<(usize, usize)> {
    let ouvre = depart + texte.get(depart..)?.find('{')?;
    let mut niveau = 0i32;
    for (i, c) in texte[ouvre..].char_indices() {
        match c {
            '{' => niveau += 1,
            '}' => {
                niveau -= 1;
                if niveau == 0 {
                    return Some((ouvre, ouvre + i));
                }
            }
            _ => {}
        }
    }
    None
}

/// Le bloc VDF d'un jeu, indenté comme Steam le fait lui-même.
fn entree(application: &str, outil: &str, creux: usize) -> String {
    let t = "\t".repeat(creux);
    format!("{t}\"{application}\"\n{t}{{\n{t}\t\"name\"\t\t\"{outil}\"\n{t}\t\"config\"\t\t\"\"\n{t}\t\"priority\"\t\t\"250\"\n{t}}}\n")
}

/// « ce jeu-là tourne avec cet outil-là », écrit dans le texte de config.vdf,
/// au seul endroit concerné. None dès que le fichier ne ressemble pas à ce
/// qu'on attend : mieux vaut ne rien faire, et le dire.
pub fn regler_proton(texte: &str, application: &str, outil: &str) -> Option<String> {
    let Some(place) = texte.find("\"CompatToolMapping\"") else {
        let pere = texte.find("\"Steam\"")?;
        let (_, ferme) = bloc(texte, pere)?;
        let ajout = format!("\t\t\t\t\"CompatToolMapping\"\n\t\t\t\t{{\n{}\t\t\t\t}}\n", entree(application, outil, 5));
        return Some(format!("{}{ajout}{}", &texte[..ferme], &texte[ferme..]));
    };
    let (ouvre, ferme) = bloc(texte, place)?;
    let mut dedans = texte[ouvre + 1..ferme].to_string();
    if let Some(ou) = dedans.find(&format!("\"{application}\"")) {
        let (so, sf) = bloc(&dedans, ou)?;
        let avant = dedans[so..=sf].to_string();
        // ("name"\s*)"[^"]*" → le premier « name » prend le nouvel outil.
        let apres = match avant.find("\"name\"") {
            Some(n) => {
                let reste = &avant[n + 6..];
                let blanc = reste.len() - reste.trim_start().len();
                let valeur = &reste[blanc..];
                match valeur.strip_prefix('"').and_then(|v| v.find('"').map(|f| f + 2)) {
                    Some(longueur) => format!("{}\"{outil}\"{}", &avant[..n + 6 + blanc], &avant[n + 6 + blanc + longueur..]),
                    None => format!("{}\t\t\t\t\t\t\"name\"\t\t\"{outil}\"\n\t\t\t\t\t}}", &avant[..avant.len() - 1]),
                }
            }
            None => format!("{}\t\t\t\t\t\t\"name\"\t\t\"{outil}\"\n\t\t\t\t\t}}", &avant[..avant.len() - 1]),
        };
        dedans = format!("{}{apres}{}", &dedans[..so], &dedans[sf + 1..]);
    } else {
        dedans = format!("{}\n{}\t\t\t\t", dedans.trim_end_matches([' ', '\t', '\n']), entree(application, outil, 5));
    }
    Some(format!("{}{dedans}{}", &texte[..=ouvre], &texte[ferme..]))
}

/// Tout ce qu'il faut pour que Rocket League démarre, fait à sa place.
/// "" si c'est prêt, sinon « steam », « jamais », « ouvert » ou « illisible ».
pub fn preparer_rocket_league() -> String {
    if !installe("flatpak", "com.valvesoftware.Steam") && !installe("apt", "steam") {
        return "steam".into();
    }
    let Some(racine) = steam_racine() else { return "jamais".into() };
    if steam_tourne() {
        return "ouvert".into();
    }
    let chemin = racine.join("config/config.vdf");
    let Ok(octets) = std::fs::read(&chemin) else { return "jamais".into() };
    let avant = String::from_utf8_lossy(&octets).into_owned();
    let Some(apres) = regler_proton(&avant, ROCKET, PROTON) else { return "illisible".into() };
    if apres == avant {
        return String::new();
    }
    let mut copie = chemin.as_os_str().to_owned();
    copie.push(".avant-grenos");
    if std::fs::write(copie, &avant).and_then(|_| std::fs::write(&chemin, &apres)).is_err() {
        return "illisible".into();
    }
    String::new()
}

/// Le réglage est-il déjà posé ?
pub fn rocket_league_prete() -> bool {
    let Some(racine) = steam_racine() else { return false };
    let Ok(octets) = std::fs::read(racine.join("config/config.vdf")) else { return false };
    let texte = String::from_utf8_lossy(&octets);
    let Some(place) = texte.find("\"CompatToolMapping\"") else { return false };
    let Some((ouvre, ferme)) = bloc(&texte, place) else { return false };
    let dedans = &texte[ouvre..ferme];
    let Some(ou) = dedans.find(&format!("\"{ROCKET}\"")) else { return false };
    bloc(dedans, ou).is_some_and(|(so, sf)| dedans[so..sf].contains(PROTON))
}

pub fn fortnite_pose() -> bool {
    nuage_desktop().exists()
}

/// Ce que l'anti-triche de Fortnite demande, et où en est la machine
/// (`grenos-anti-triche etat` : des lignes clé=oui|non).
pub fn anti_triche() -> Value {
    let sortie = sortie_bornee("/usr/lib/grenos/grenos-anti-triche", &["etat"], Duration::from_secs(5))
        .map(|(_, s)| s).unwrap_or_default();
    lire_anti_triche(&sortie)
}

fn lire_anti_triche(sortie: &str) -> Value {
    let mut etat = serde_json::Map::new();
    for ligne in sortie.lines() {
        if let Some((cle, valeur)) = ligne.split_once('=') {
            let valeur = valeur.trim();
            etat.insert(cle.trim().to_string(), match valeur {
                "oui" => Value::Bool(true),
                "non" => Value::Bool(false),
                _ => Value::String(valeur.to_string()),
            });
        }
    }
    Value::Object(etat)
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn anti_triche_se_lit() {
        let v = lire_anti_triche("secure_boot=oui\niommu_bios=non\nservice=non\ncode=482913\nbruit\n");
        assert_eq!(v["code"], "482913");
        assert_eq!(v["secure_boot"], true);
        assert_eq!(v["iommu_bios"], false);
        assert_eq!(v["service"], false);
        assert!(v.get("bruit").is_none());
        assert_eq!(lire_anti_triche(""), json!({}));
    }

    const CONFIG: &str = "\"InstallConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"Valve\"\n\t\t{\n\t\t\t\"Steam\"\n\t\t\t{\n\t\t\t\t\"AutoUpdateWindowEnabled\"\t\t\"0\"\n\t\t\t}\n\t\t}\n\t}\n}\n";

    #[test]
    fn rocket_league_tourne_avec_proton_experimental() {
        let pose = regler_proton(CONFIG, ROCKET, PROTON).unwrap();
        assert!(pose.contains("\"CompatToolMapping\"\n\t\t\t\t{\n\t\t\t\t\t\"252950\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"name\"\t\t\"proton_experimental\""), "{pose}");
        assert!(pose.contains("\"AutoUpdateWindowEnabled\""), "rien d'autre ne part");
        assert_eq!(regler_proton(&pose, ROCKET, PROTON).unwrap(), pose, "une seconde fois : pareil");
        let autre = regler_proton(&pose, ROCKET, "proton_9").unwrap();
        assert!(autre.contains("\"name\"\t\t\"proton_9\"") && !autre.contains(PROTON), "seul l'outil nommé change");
        let deux = regler_proton(&pose, "1091500", PROTON).unwrap();
        assert!(deux.contains("\"1091500\"") && deux.contains("\"252950\""));
        assert!(regler_proton("\"autre\"\n{\n}\n", ROCKET, PROTON).is_none(), "pas de bloc Steam : rien");
        assert!(regler_proton("\"Steam\" {", ROCKET, PROTON).is_none(), "coupé : rien");
    }
}
