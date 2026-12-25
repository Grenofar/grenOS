//! Ce que tous les programmes partagent : lire et écrire un fichier sans
//! paniquer, l'heure locale, et un nombre dans un JSON qui l'écrit en
//! nombre ou en texte (lsblk fait les deux selon sa version).

use serde_json::Value;
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Le dossier de la personne ($HOME).
pub fn maison() -> std::path::PathBuf {
    std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::PathBuf::from("/"))
}

/// Le contenu d'un fichier, ou "" s'il est illisible (comme `lire` en Python).
pub fn lire(chemin: impl AsRef<Path>) -> String {
    fs::read(chemin).map(|o| String::from_utf8_lossy(&o).into_owned()).unwrap_or_default()
}

/// Écrit un fichier en entier, dossiers compris, avec ces droits.
pub fn ecrire(chemin: impl AsRef<Path>, texte: &str, mode: u32) -> std::io::Result<()> {
    let chemin = chemin.as_ref();
    if let Some(dossier) = chemin.parent() {
        fs::create_dir_all(dossier)?;
    }
    let mut f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(mode).open(chemin)?;
    f.write_all(texte.as_bytes())?;
    drop(f);
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(chemin, fs::Permissions::from_mode(mode))
}

/// Écrit un fichier d'un coup : un voisin qui le lit au même moment voit
/// l'ancien ou le nouveau, jamais une moitié — et une coupure non plus.
pub fn ecrire_dun_coup(chemin: impl AsRef<Path>, texte: &str, mode: u32) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NUMERO: AtomicU32 = AtomicU32::new(0);
    let chemin = chemin.as_ref();
    let nom = chemin.file_name().and_then(|n| n.to_str()).unwrap_or("fichier");
    let neuf = chemin.with_file_name(format!(".{nom}.{}-{}", std::process::id(), NUMERO.fetch_add(1, Ordering::Relaxed)));
    ecrire(&neuf, texte, mode).and_then(|_| fs::rename(&neuf, chemin)).inspect_err(|_| {
        let _ = fs::remove_file(&neuf);
    })
}

/// Lance un programme sans attendre sa fin, et ramasse son code quand elle
/// vient. Un `spawn()` jamais attendu laisse un processus zombie sous un
/// programme qui vit toute la session.
pub fn lancer_sans_attendre(commande: &mut std::process::Command) -> bool {
    match commande.spawn() {
        Ok(mut e) => {
            std::thread::spawn(move || {
                let _ = e.wait();
            });
            true
        }
        Err(_) => false,
    }
}

/// « HH:MM:SS », heure locale.
pub fn heure() -> String {
    // SAFETY: time et localtime_r n'écrivent que dans `tm`, qui nous appartient.
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec)
    }
}

/// Un entier positif, écrit en nombre ou en texte ; 0 sinon.
pub fn entier(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// Un texte, ou "" (null, absent, autre chose).
pub fn texte(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}

/// Vrai pour true, 1 ou "1" (lsblk : ROTA, RO).
pub fn vrai(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0) != 0,
        Some(Value::String(s)) => s == "1" || s == "true",
        _ => false,
    }
}

#[cfg(test)]
mod essais {
    use super::*;
    use serde_json::json;

    #[test]
    fn les_nombres_de_lsblk() {
        assert_eq!(entier(Some(&json!(512))), 512);
        assert_eq!(entier(Some(&json!("4096"))), 4096);
        assert_eq!(entier(Some(&json!(null))), 0);
        assert!(vrai(Some(&json!(true))) && vrai(Some(&json!("1"))) && !vrai(Some(&json!(false))));
    }

    #[test]
    fn ecrire_puis_lire() {
        let d = std::env::temp_dir().join(format!("grenos-commun-{}", std::process::id()));
        let f = d.join("a/b.txt");
        ecrire(&f, "bonjour\n", 0o600).unwrap();
        assert_eq!(lire(&f), "bonjour\n");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(lire(d.join("absent")), "");
        // D'un coup : le contenu et les droits, et aucun brouillon ne reste.
        ecrire_dun_coup(&f, "au revoir\n", 0o600).unwrap();
        assert_eq!(lire(&f), "au revoir\n");
        assert_eq!(fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::read_dir(d.join("a")).unwrap().count(), 1);
        let _ = fs::remove_dir_all(d);
    }
}
