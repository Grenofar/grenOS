//! Ce que les programmes Steam de grenOS partagent : le format texte de
//! Steam (.vdf), « Steam tourne-t-il ? », et une écriture qui ne laisse
//! jamais un fichier à moitié écrit. Chaque programme n'écrit que Steam
//! FERMÉ : Steam garde ses fichiers en mémoire et les réécrit en quittant.

pub mod bibliotheques;
pub mod manettes;
pub mod menus;
pub mod sans_conteneur;
pub mod shaders;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Le dossier de Steam Flatpak.
pub const STEAM: &str = ".var/app/com.valvesoftware.Steam/.local/share/Steam";

pub fn maison() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

pub fn dire(qui: &str, texte: &str) {
    eprintln!("grenos: {qui} : {texte}");
}

/// Un chemin de .vdf : les noms de blocs, en minuscules.
pub type Chemin = Vec<String>;

/// Les blocs et les valeurs d'un .vdf texte, et leur place dans le texte
/// (en octets).
/// blocs : chemin → (juste après « { », position de « } »)
/// valeurs : chemin + clé → (début, fin) du texte entre les guillemets
#[derive(Debug, Default)]
pub struct Vdf {
    pub blocs: HashMap<Chemin, (usize, usize)>,
    pub valeurs: HashMap<Chemin, (usize, usize)>,
}

pub fn chemin(noms: &[&str]) -> Chemin {
    noms.iter().map(|n| n.to_lowercase()).collect()
}

/// Lit un .vdf ; Err si le texte n'est pas un .vdf bien fermé.
pub fn lire_vdf(texte: &str) -> Result<Vdf, String> {
    let octets = texte.as_bytes();
    let mut vdf = Vdf::default();
    let mut pile: Vec<(String, usize)> = Vec::new();
    let mut cle: Option<String> = None;
    let mut pos = 0;
    while pos < octets.len() {
        let reste = &texte[pos..];
        let c = reste.chars().next().unwrap_or(' ');
        if c.is_whitespace() {
            pos += c.len_utf8();
        } else if reste.starts_with("//") {
            pos += reste.find('\n').unwrap_or(reste.len());
        } else if c == '"' {
            let debut = pos + 1;
            let mut i = debut;
            loop {
                match octets.get(i) {
                    None => return Err("fichier coupé".into()),
                    Some(b'\\') if i + 1 < octets.len() => i += 2,
                    Some(b'"') => break,
                    Some(_) => i += 1,
                }
            }
            let fin = i;
            pos = fin + 1;
            match cle.take() {
                None => cle = Some(texte[debut..fin].to_string()),
                Some(k) => {
                    let mut ch: Chemin = pile.iter().map(|(n, _)| n.clone()).collect();
                    ch.push(k.to_lowercase());
                    vdf.valeurs.entry(ch).or_insert((debut, fin));
                }
            }
        } else if c == '{' {
            let Some(k) = cle.take() else { return Err("un bloc sans nom".into()) };
            pos += 1;
            pile.push((k.to_lowercase(), pos));
        } else if c == '}' {
            if cle.is_some() || pile.is_empty() {
                return Err("une accolade en trop".into());
            }
            let ch: Chemin = pile.iter().map(|(n, _)| n.clone()).collect();
            let debut = pile.last().map(|(_, d)| *d).unwrap_or(0);
            vdf.blocs.entry(ch).or_insert((debut, pos));
            pile.pop();
            pos += 1;
        } else {
            return Err(format!("illisible à la position {pos}"));
        }
    }
    if !pile.is_empty() || cle.is_some() {
        return Err("fichier coupé".into());
    }
    Ok(vdf)
}

/// Steam Flatpak a-t-il une instance ? (Son tube ne suffit pas : Steam le
/// ferme avant d'avoir fini de quitter.) Dans le doute, oui : on n'écrit pas.
pub fn steam_tourne() -> bool {
    match Command::new("flatpak").args(["ps", "--columns=application"]).output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).contains("com.valvesoftware.Steam"),
        Err(_) => true,
    }
}

pub fn lire(chemin: &Path) -> std::io::Result<String> {
    std::fs::read_to_string(chemin)
}

/// Écrit à côté, puis remplace : jamais un fichier de Steam à moitié écrit.
pub fn ecrire(chemin: &Path, texte: &str) -> std::io::Result<()> {
    let mut tmp = chemin.as_os_str().to_owned();
    tmp.push(".grenos-tmp");
    std::fs::write(&tmp, texte)?;
    std::fs::rename(&tmp, chemin)
}

/// Garde l'original une fois, à côté (« .avant-grenos »).
pub fn garder_l_original(chemin: &Path, texte: &str) -> std::io::Result<()> {
    let mut avant = chemin.as_os_str().to_owned();
    avant.push(".avant-grenos");
    let avant = PathBuf::from(avant);
    if !avant.exists() {
        ecrire(&avant, texte)?;
    }
    Ok(())
}

/// Les fichiers qui correspondent à `<dossier>/*/<suite>`, triés.
pub fn sous_dossiers(dossier: &Path, suite: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dossier).map(|d| {
        d.flatten().map(|e| e.path().join(suite)).filter(|p| p.is_file()).collect()
    }).unwrap_or_default();
    v.sort();
    v
}

/// Le veilleur commun : une passe tout de suite, puis toutes les 10 s tant
/// que ce n'est pas fait. Une erreur se dit une fois, et on réessaie.
pub fn veiller<F: FnMut() -> Result<Option<&'static str>, String>>(qui: &str, mut passe: F, jusqu_au_bout: bool) {
    let mut dernier: Option<String> = None;
    loop {
        match passe() {
            Ok(Some(_)) if !jusqu_au_bout => return,
            Ok(_) => {}
            Err(e) => {
                if dernier.as_deref() != Some(e.as_str()) {
                    dire(qui, &format!("{e}, rien n'est écrit"));
                    dernier = Some(e);
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
}

/// `--une-fois` : une passe, sa réponse sur la sortie.
pub fn une_fois<F: FnOnce() -> Result<Option<&'static str>, String>>(qui: &str, passe: F) -> i32 {
    match passe() {
        Ok(r) => {
            println!("{}", r.unwrap_or("à refaire (Steam ouvert ou jamais lancé)"));
            0
        }
        Err(e) => {
            dire(qui, &format!("{e}, rien n'est écrit"));
            1
        }
    }
}

#[cfg(test)]
pub mod essais {
    use std::path::PathBuf;

    /// Un dossier vide pour un essai.
    pub fn dossier(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("grenos-steam-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}
