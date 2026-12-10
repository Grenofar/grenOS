//! /usr/bin/grenos-fichiers — l'explorateur (grenos-ui, page « fichiers »),
//! ouvert sur un dossier : un chemin, ou une adresse file:// (ce que donnent
//! les autres applications). Un fichier ouvre son dossier.
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};

/// « file:///home/lea/Mes%20images » → « /home/lea/Mes images ».
fn chemin_de(adresse: &str) -> String {
    let Some(reste) = adresse.strip_prefix("file://") else { return adresse.to_string() };
    let chemin = reste.find('/').map(|i| &reste[i..]).unwrap_or("/");
    let octets = chemin.as_bytes();
    let mut sortie = Vec::new();
    let mut i = 0;
    while i < octets.len() {
        if octets[i] == b'%' && i + 2 < octets.len() {
            if let Ok(o) = u8::from_str_radix(&chemin[i + 1..i + 3], 16) {
                sortie.push(o);
                i += 3;
                continue;
            }
        }
        sortie.push(octets[i]);
        i += 1;
    }
    String::from_utf8_lossy(&sortie).into_owned()
}

fn absolu(p: &Path) -> PathBuf {
    if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(p) }
}

fn main() {
    let depart = std::env::args().nth(1).filter(|a| a != "--python").map(|a| chemin_de(&a)).unwrap_or_default();
    let page = if depart.is_empty() {
        "fichiers".to_string()
    } else {
        let mut p = absolu(Path::new(&depart));
        if !p.is_dir() {
            p = p.parent().map(Path::to_path_buf).unwrap_or(p);
        }
        format!("fichiers:{}", p.display())
    };
    let e = std::process::Command::new("/usr/bin/grenos-ui").arg(page).exec();
    eprintln!("grenos-fichiers : grenos-ui ne s'ouvre pas ({e})");
    std::process::exit(1);
}

#[cfg(test)]
mod essais {
    #[test]
    fn les_adresses_file() {
        assert_eq!(super::chemin_de("file:///home/lea/Mes%20images"), "/home/lea/Mes images");
        assert_eq!(super::chemin_de("file://localhost/tmp/%C3%A9t%C3%A9"), "/tmp/été");
        assert_eq!(super::chemin_de("/home/lea"), "/home/lea");
    }
}
