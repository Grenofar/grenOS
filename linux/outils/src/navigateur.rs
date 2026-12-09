//! Le navigateur principal : celui qui ouvre TOUS les liens (23 novembre,
//! en Rust le 9 décembre).
//!
//! Grenofar : « qu'on puisse choisir le navigateur principal — si je veux me
//! connecter à Google, je choisis juste mon compte, celui que j'ai enregistré
//! dans mon navigateur principal ». Le choix est écrit dans
//! ~/.config/mimeapps.list (la norme freedesktop), que lisent xdg-open,
//! GTK/GIO et le portail des Flatpak — donc toutes les applications.

use crate::commun::maison;
use serde::Serialize;
use std::path::PathBuf;
use std::process::Command;

/// Ce qu'un navigateur principal ouvre : les liens web et les pages locales.
pub const TYPES: [&str; 6] = [
    "x-scheme-handler/http", "x-scheme-handler/https", "x-scheme-handler/about",
    "x-scheme-handler/unknown", "text/html", "application/xhtml+xml",
];

fn config() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| maison().join(".config"))
}

pub fn mimeapps() -> PathBuf {
    config().join("mimeapps.list")
}

/// Où vivent les entrées d'applications, de la plus personnelle à la plus
/// générale — Flatpak compris (Opera, Brave, Chrome… y sont souvent).
pub fn dossiers() -> Vec<PathBuf> {
    let perso = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| maison().join(".local/share"));
    let systeme = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut liste = vec![perso.clone(), perso.join("flatpak/exports/share"), PathBuf::from("/var/lib/flatpak/exports/share")];
    liste.extend(systeme.split(':').filter(|s| !s.is_empty()).map(PathBuf::from));
    let mut rendus: Vec<PathBuf> = Vec::new();
    for d in liste {
        let d = d.join("applications");
        if !rendus.contains(&d) && d.is_dir() {
            rendus.push(d);
        }
    }
    rendus
}

/// Les champs de [Desktop Entry] (le premier de chaque clé), vide si illisible.
pub fn entree(texte: &str) -> Vec<(String, String)> {
    let (mut champs, mut dedans): (Vec<(String, String)>, bool) = (Vec::new(), false);
    for ligne in texte.lines() {
        let ligne = ligne.trim();
        if ligne.starts_with('[') {
            dedans = ligne == "[Desktop Entry]";
            continue;
        }
        if let (true, Some((c, v))) = (dedans, ligne.split_once('=')) {
            let c = c.trim().to_string();
            if !champs.iter().any(|(k, _)| *k == c) {
                champs.push((c, v.trim().to_string()));
            }
        }
    }
    champs
}

pub fn champ<'a>(champs: &'a [(String, String)], cle: &str) -> Option<&'a str> {
    champs.iter().find(|(k, _)| k == cle).map(|(_, v)| v.as_str())
}

/// Un navigateur web : il se déclare comme tel ET sait ouvrir https.
pub fn est_navigateur(champs: &[(String, String)]) -> bool {
    if champ(champs, "Type").unwrap_or("Application") != "Application" {
        return false;
    }
    let vrai = |c: &str| champ(champs, c).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    if vrai("NoDisplay") || vrai("Hidden") {
        return false;
    }
    champ(champs, "Categories").unwrap_or("").split(';').any(|c| c == "WebBrowser")
        && champ(champs, "MimeType").unwrap_or("").split(';').any(|t| t == "x-scheme-handler/https")
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Navigateur {
    pub id: String,
    pub nom: String,
    pub actuel: bool,
}

/// Un navigateur par identifiant, le premier trouvé l'emporte (celui du
/// compte masque celui du système).
pub fn liste() -> Vec<Navigateur> {
    let actuel_id = actuel();
    let (mut trouves, mut vus): (Vec<Navigateur>, Vec<String>) = (Vec::new(), Vec::new());
    for dossier in dossiers() {
        let mut noms: Vec<String> = std::fs::read_dir(&dossier).map(|d| {
            d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()
        }).unwrap_or_default();
        noms.sort();
        for nom in noms {
            if !nom.ends_with(".desktop") || vus.contains(&nom) {
                continue;
            }
            vus.push(nom.clone());
            let champs = entree(&crate::commun::lire(dossier.join(&nom)));
            if !est_navigateur(&champs) {
                continue;
            }
            let affiche = champ(&champs, "Name[fr]").or(champ(&champs, "Name")).map(String::from)
                .unwrap_or_else(|| nom.trim_end_matches(".desktop").to_string());
            trouves.push(Navigateur { actuel: nom == actuel_id, id: nom, nom: affiche });
        }
    }
    trouves.sort_by_key(|n| n.nom.to_lowercase());
    trouves
}

/// Un fichier .ini comme mimeapps.list : des sections, des clés dans leur
/// ordre. Comme configparser de Python : les commentaires ne survivent pas
/// à une réécriture.
#[derive(Default, Debug, PartialEq)]
pub struct Ini {
    pub sections: Vec<(String, Vec<(String, String)>)>,
}

impl Ini {
    pub fn lire(texte: &str) -> Self {
        let mut ini = Ini::default();
        for ligne in texte.lines() {
            let l = ligne.trim();
            if l.is_empty() || l.starts_with('#') || l.starts_with(';') {
                continue;
            }
            if let Some(nom) = l.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
                if !ini.sections.iter().any(|(s, _)| s == nom) {
                    ini.sections.push((nom.to_string(), Vec::new()));
                }
                continue;
            }
            if let (Some((_, cles)), Some((c, v))) = (ini.sections.last_mut(), l.split_once('=')) {
                let c = c.trim().to_string();
                match cles.iter_mut().find(|(k, _)| *k == c) {
                    Some(e) => e.1 = v.trim().to_string(),
                    None => cles.push((c, v.trim().to_string())),
                }
            }
        }
        ini
    }

    pub fn get(&self, section: &str, cle: &str) -> Option<&str> {
        self.sections.iter().find(|(s, _)| s == section)?.1.iter().find(|(k, _)| k == cle).map(|(_, v)| v.as_str())
    }

    pub fn set(&mut self, section: &str, cle: &str, valeur: &str) {
        if !self.sections.iter().any(|(s, _)| s == section) {
            self.sections.push((section.to_string(), Vec::new()));
        }
        let cles = &mut self.sections.iter_mut().find(|(s, _)| s == section).unwrap().1;
        match cles.iter_mut().find(|(k, _)| k == cle) {
            Some(e) => e.1 = valeur.to_string(),
            None => cles.push((cle.to_string(), valeur.to_string())),
        }
    }

    pub fn ecrire(&self) -> String {
        self.sections.iter().map(|(s, cles)| {
            let corps: String = cles.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
            format!("[{s}]\n{corps}\n")
        }).collect()
    }
}

/// L'identifiant du navigateur principal (« com.opera.Opera.desktop »), ou
/// "" si aucun n'est désigné.
pub fn actuel() -> String {
    let ini = Ini::lire(&crate::commun::lire(mimeapps()));
    let premier = ini.get("Default Applications", "x-scheme-handler/https").unwrap_or("").split(';').next().unwrap_or("").trim().to_string();
    if !premier.is_empty() {
        return premier;
    }
    Command::new("xdg-mime").args(["query", "default", "x-scheme-handler/https"]).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// mimeapps.list avec ce navigateur pour tous les liens.
pub fn regler(texte: &str, identifiant: &str) -> String {
    let mut ini = Ini::lire(texte);
    for section in ["Default Applications", "Added Associations"] {
        if !ini.sections.iter().any(|(s, _)| s == section) {
            ini.sections.push((section.to_string(), Vec::new()));
        }
    }
    for t in TYPES {
        ini.set("Default Applications", t, identifiant);
        let deja: Vec<String> = ini.get("Added Associations", t).unwrap_or("").split(';')
            .filter(|x| !x.is_empty() && *x != identifiant).map(String::from).collect();
        let mut tous = vec![identifiant.to_string()];
        tous.extend(deja);
        ini.set("Added Associations", t, &format!("{};", tous.join(";")));
    }
    ini.ecrire()
}

/// Fait de ce navigateur celui qui ouvre tous les liens. Rendu : "" ou la
/// phrase qui dit pourquoi non.
pub fn choisir(identifiant: &str) -> String {
    if !liste().iter().any(|n| n.id == identifiant) {
        return "Ce navigateur n'est pas installé sur cette machine.".into();
    }
    let chemin = mimeapps();
    let nouveau = regler(&crate::commun::lire(&chemin), identifiant);
    let mut tmp = chemin.as_os_str().to_owned();
    tmp.push(".tmp");
    let ecrit = crate::commun::ecrire(&tmp, &nouveau, 0o644).and_then(|_| std::fs::rename(&tmp, &chemin))
        .and_then(|_| crate::commun::ecrire(maison().join(".config/grenos/navigateur"), &format!("{identifiant}\n"), 0o644));
    match ecrit {
        Ok(()) => String::new(),
        Err(e) => format!("Le choix n'a pas pu être enregistré : {e}"),
    }
}

/// Ouvre le navigateur principal (sur ces adresses, s'il y en a).
pub fn ouvrir(adresses: &[String]) -> i32 {
    let identifiant = actuel();
    if !identifiant.is_empty() {
        let nom = identifiant.strip_suffix(".desktop").unwrap_or(&identifiant);
        if Command::new("gtk-launch").arg(nom).args(adresses).status().is_ok_and(|s| s.success()) {
            return 0;
        }
    }
    for repli in ["x-www-browser", "firefox-esr"] {
        if let Ok(s) = Command::new(repli).args(adresses).status() {
            return s.code().unwrap_or(1);
        }
    }
    1
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn un_navigateur_se_reconnait() {
        let opera = entree("[Desktop Entry]\nName=Opera\nName[fr]=Opéra\nCategories=Network;WebBrowser;\nMimeType=text/html;x-scheme-handler/https;\n[Desktop Action new]\nName=Autre\n");
        assert!(est_navigateur(&opera));
        assert_eq!(champ(&opera, "Name"), Some("Opera"), "le premier Name, pas celui d'une action");
        let cache = entree("[Desktop Entry]\nNoDisplay=true\nCategories=WebBrowser;\nMimeType=x-scheme-handler/https;\n");
        assert!(!est_navigateur(&cache));
        let lecteur = entree("[Desktop Entry]\nCategories=Office;\nMimeType=x-scheme-handler/https;\n");
        assert!(!est_navigateur(&lecteur));
    }

    #[test]
    fn mimeapps_list() {
        let avant = "[Default Applications]\ntext/plain=org.gnome.TextEditor.desktop\nx-scheme-handler/https=firefox-esr.desktop\n\n[Added Associations]\nx-scheme-handler/https=firefox-esr.desktop;\n";
        let apres = regler(avant, "com.opera.Opera.desktop");
        let ini = Ini::lire(&apres);
        for t in TYPES {
            assert_eq!(ini.get("Default Applications", t), Some("com.opera.Opera.desktop"));
        }
        assert_eq!(ini.get("Default Applications", "text/plain"), Some("org.gnome.TextEditor.desktop"), "le reste ne bouge pas");
        assert_eq!(ini.get("Added Associations", "x-scheme-handler/https"), Some("com.opera.Opera.desktop;firefox-esr.desktop;"));
        assert_eq!(regler(&apres, "com.opera.Opera.desktop"), apres, "une seconde fois : pareil");
        let neuf = Ini::lire(&regler("", "brave.desktop"));
        assert_eq!(neuf.get("Added Associations", "text/html"), Some("brave.desktop;"));
    }
}
