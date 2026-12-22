//! Le stockage du serveur : un dossier à toi, qu'on remplit et qu'on vide
//! depuis GrenServeurs. On n'en sort jamais : ni par « .. », ni par un lien.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

pub fn racine() -> PathBuf {
    if let Some(d) = std::env::var_os("GRENOS_STOCKAGE") {
        return d.into();
    }
    if cfg!(windows) { crate::commun::maison().join("GrenServeur") } else { "/srv/stockage".into() }
}

/// Le vrai chemin d'un chemin du stockage. Le DOSSIER qui le contient doit
/// exister et être dans la racine une fois les liens suivis.
fn dedans(relatif: &str) -> Result<PathBuf, String> {
    let refus = || "Ce chemin sort du stockage.".to_string();
    let base = racine();
    std::fs::create_dir_all(&base).map_err(|e| format!("{} : {e}", base.display()))?;
    let base = base.canonicalize().map_err(|e| e.to_string())?;
    let mut p = base.clone();
    for m in Path::new(relatif.trim_start_matches(['/', '\\'])).components() {
        match m {
            Component::Normal(x) => p.push(x),
            Component::CurDir => {}
            _ => return Err(refus()),
        }
    }
    if p == base {
        return Ok(p);
    }
    let parent = p.parent().ok_or_else(refus)?.canonicalize().map_err(|_| "Ce dossier n'existe pas.".to_string())?;
    if !parent.starts_with(&base) {
        return Err(refus());
    }
    Ok(parent.join(p.file_name().ok_or_else(refus)?))
}

/// Pareil, pour quelque chose qui existe : un lien vers l'extérieur est refusé.
fn existant(relatif: &str) -> Result<PathBuf, String> {
    let p = dedans(relatif)?.canonicalize().map_err(|_| "Ce fichier n'existe plus.".to_string())?;
    let base = racine().canonicalize().map_err(|e| e.to_string())?;
    if p.starts_with(&base) { Ok(p) } else { Err("Ce chemin sort du stockage.".into()) }
}

pub fn liste(relatif: &str) -> Result<Value, String> {
    let d = existant(relatif)?;
    let mut v: Vec<(bool, String, u64, u64)> = std::fs::read_dir(&d).map_err(|_| "Ce dossier ne s'ouvre pas.".to_string())?.flatten().filter_map(|e| {
        let m = e.metadata().ok()?;
        let nom = e.file_name().into_string().ok()?;
        let date = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        (!nom.ends_with(".partiel")).then_some((!m.is_dir(), nom, m.len(), date))
    }).collect();
    v.sort_by(|a, b| (a.0, a.1.to_lowercase()).cmp(&(b.0, b.1.to_lowercase())));
    Ok(json!(v.iter().map(|(f, n, t, d)| json!({"nom": n, "dossier": !f, "taille": t, "date": d})).collect::<Vec<_>>()))
}

pub fn creer(relatif: &str) -> Result<Value, String> {
    std::fs::create_dir(dedans(relatif)?).map(|_| json!(true)).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => "Ce nom est déjà pris.".into(),
        _ => e.to_string(),
    })
}

pub fn renommer(de: &str, vers: &str) -> Result<Value, String> {
    let (a, b) = (dedans(de)?, dedans(vers)?);
    if b.symlink_metadata().is_ok() {
        return Err("Ce nom est déjà pris.".into());
    }
    std::fs::rename(a, b).map(|_| json!(true)).map_err(|e| e.to_string())
}

pub fn effacer(relatif: &str) -> Result<Value, String> {
    let p = dedans(relatif)?;
    if p == racine().canonicalize().map_err(|e| e.to_string())? {
        return Err("Le stockage lui-même ne s'efface pas.".into());
    }
    // Un lien s'efface lui-même, jamais ce qu'il montre.
    let m = p.symlink_metadata().map_err(|_| "Ce fichier n'existe plus.".to_string())?;
    if m.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }.map(|_| json!(true)).map_err(|e| e.to_string())
}

/// Reçoit un fichier sur l'entrée. Écrit à côté, puis renommé : une coupure ne
/// laisse jamais un fichier tronqué sous son vrai nom.
pub fn recevoir(relatif: &str, taille: u64, entree: &mut dyn Read) -> Result<(), String> {
    let p = dedans(relatif)?;
    if p.is_dir() {
        return Err("Un dossier porte déjà ce nom.".into());
    }
    let mut nom = p.file_name().unwrap_or_default().to_os_string();
    nom.push(".partiel");
    let provisoire = p.with_file_name(nom);
    let r = (|| {
        let mut f = std::fs::File::create(&provisoire)?;
        let n = std::io::copy(&mut entree.take(taille), &mut f)?;
        if n != taille {
            return Err(std::io::Error::other("l'envoi s'est interrompu"));
        }
        f.sync_all()?;
        std::fs::rename(&provisoire, &p)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&provisoire);
    }
    r.map_err(|e: std::io::Error| e.to_string())
}

/// Donne un fichier : sa taille sur une ligne, puis ses octets.
pub fn donner(relatif: &str, vers: &mut dyn Write) -> Result<(), String> {
    let p = existant(relatif)?;
    if !p.is_file() {
        return Err("Un dossier ne se télécharge pas d'un coup : ouvre-le.".into());
    }
    let f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let n = f.metadata().map_err(|e| e.to_string())?.len();
    writeln!(vers, "{n}").and_then(|_| std::io::copy(&mut (&f).take(n), vers)).and_then(|_| vers.flush()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn on_ne_sort_pas_du_stockage() {
        let d = std::env::temp_dir().join(format!("grenserveur-stock-{}", std::process::id()));
        std::fs::create_dir_all(d.join("s")).unwrap();
        std::fs::write(d.join("secret"), "x").unwrap();
        std::env::set_var("GRENOS_STOCKAGE", d.join("s"));
        assert!(liste("..").is_err() && liste("a/../../").is_err());
        assert!(effacer("").is_err() && effacer("/").is_err());
        creer("photos").unwrap();
        assert!(creer("photos").is_err());
        recevoir("photos/a.txt", 5, &mut &b"salut"[..]).unwrap();
        assert!(recevoir("photos/b.txt", 9, &mut &b"court"[..]).is_err());
        assert_eq!(liste("photos").unwrap().as_array().unwrap().len(), 1);
        let mut o = Vec::new();
        donner("/photos/a.txt", &mut o).unwrap();
        assert_eq!(o, b"5\nsalut");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&d, d.join("s/lien")).unwrap();
            assert!(liste("lien").is_err() && donner("lien/secret", &mut Vec::new()).is_err());
            assert!(recevoir("lien/x", 1, &mut &b"x"[..]).is_err() && effacer("lien/secret").is_err());
            effacer("lien").unwrap();
            assert!(d.join("secret").exists());
        }
        renommer("photos/a.txt", "photos/c.txt").unwrap();
        effacer("photos").unwrap();
        let _ = std::fs::remove_dir_all(d);
    }
}
