//! Les applications d'un serveur et ses mises à jour. Le catalogue est à lui :
//! des services (site web, base de données, partage…), tous dans Debian.
//!
//! `--no-install-recommends` partout : c'est la première raison pour laquelle
//! un serveur grossit. Ce qu'une application demande vraiment en plus est
//! écrit dans sa fiche (`paquets`).

use crate::commun::{lire, reussit, sortie};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const CATALOGUE: &str = "/usr/share/grenos-serveur/catalogue.json";
pub const COMPTE_MAJ: &str = "/var/lib/grenos-serveur/maj";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fiche {
    pub slug: String,
    pub nom: String,
    pub rayon: String,
    pub description: String,
    /// Le premier paquet dit si l'application est installée.
    pub paquets: Vec<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub apres: String,
    pub site: String,
}

pub fn catalogue() -> Vec<Fiche> {
    let chemin = std::env::var("GRENOS_CATALOGUE").unwrap_or_else(|_| CATALOGUE.into());
    serde_json::from_str::<Value>(&lire(chemin)).ok().and_then(|v| serde_json::from_value(v["applications"].clone()).ok()).unwrap_or_default()
}

/// Un nom de paquet Debian, jamais une option ni une version.
pub fn paquet_valable(p: &str) -> bool {
    p.len() >= 2 && p.len() < 100 && p.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+-.".contains(c))
}

pub fn installes() -> std::collections::HashSet<String> {
    sortie("dpkg-query", &["-W", "-f=${Package} ${db:Status-Status}\n"]).1.lines()
        .filter_map(|l| l.strip_suffix(" installed").map(String::from)).collect()
}

pub fn liste() -> Result<Value, String> {
    if cfg!(windows) {
        return Err("Sous Windows, les applications s'installent encore à la main.".into());
    }
    let la = installes();
    Ok(json!(catalogue().iter().map(|f| {
        let mut v = json!(f);
        v["installe"] = json!(f.paquets.first().is_some_and(|p| la.contains(p)));
        v
    }).collect::<Vec<_>>()))
}

/// Tout Debian, quand le catalogue n'a pas ce qu'on cherche.
pub fn chercher(mot: &str) -> Vec<(String, String)> {
    if mot.is_empty() || mot.starts_with('-') {
        return Vec::new();
    }
    // apt-cache lit une expression régulière : « c++ » n'en est pas une bonne.
    let sur: String = mot.chars().flat_map(|c| if c.is_alphanumeric() || c == '-' || c == ' ' { vec![c] } else { vec!['\\', c] }).collect();
    sortie("apt-cache", &["search", "--names-only", &sur]).1.lines()
        .filter_map(|l| l.split_once(" - ").map(|(a, b)| (a.to_string(), b.to_string()))).take(60).collect()
}

/// Les paquets d'une fiche, ou un paquet Debian nommé tel quel.
pub fn paquets_de(nom: &str) -> Option<(String, Vec<String>, Option<Fiche>)> {
    let bas = nom.to_lowercase();
    if let Some(f) = catalogue().into_iter().find(|f| f.slug == bas || f.nom.to_lowercase() == bas) {
        return Some((f.nom.clone(), f.paquets.clone(), Some(f)));
    }
    (paquet_valable(nom) && reussit("apt-cache", &["show", "--no-all-versions", nom])).then(|| (nom.to_string(), vec![nom.to_string()], None))
}

const APT: &str = "export DEBIAN_FRONTEND=noninteractive APT_LISTCHANGES_FRONTEND=none LC_ALL=C.UTF-8; apt() { apt-get -o DPkg::Lock::Timeout=120 -o Dpkg::Options::=--force-confdef -o Dpkg::Options::=--force-confold -o Dpkg::Use-Pty=0 \"$@\"; }; ";
const COMPTER: &str = "mkdir -p /var/lib/grenos-serveur && apt -s full-upgrade | grep -c '^Inst ' > /var/lib/grenos-serveur/maj || true; ";

/// Le script shell d'une action. Les paquets sont déjà vérifiés.
pub fn script(action: &str, paquets: &[String]) -> Result<String, String> {
    if paquets.iter().any(|p| !paquet_valable(p)) {
        return Err("Ce nom de paquet est refusé.".into());
    }
    let p = paquets.join(" ");
    Ok(match action {
        "installer" if !p.is_empty() => format!("{APT}apt update -qq; apt install -y --no-install-recommends {p}; c=$?; apt clean; exit $c"),
        // « purge » : un service enlevé ne laisse pas ses réglages derrière lui.
        // Ses DONNÉES (bases, sites) restent, sauf si le paquet en décide autrement.
        "enlever" if !p.is_empty() => format!("{APT}apt remove -y {p} && apt autoremove -y"),
        "maj" => format!("{APT}apt update -qq && apt full-upgrade -y --no-install-recommends; c=$?; apt autoremove -y -qq; apt clean; {COMPTER}exit $c"),
        "verifier" => format!("{APT}apt update -qq; c=$?; {COMPTER}cat {COMPTE_MAJ}; exit $c"),
        _ => return Err("action inconnue".into()),
    })
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn les_paquets() {
        assert!(paquet_valable("nginx") && paquet_valable("g++") && paquet_valable("libssl3t64"));
        assert!(!paquet_valable("-y") && !paquet_valable("a;b") && !paquet_valable("x=1") && !paquet_valable("Nginx"));
        assert!(script("installer", &["nginx".into(), "$(x)".into()]).is_err());
        assert!(script("installer", &[]).is_err() && script("maj", &[]).is_ok());
    }

    #[test]
    fn le_catalogue_se_lit() {
        std::env::set_var("GRENOS_CATALOGUE", concat!(env!("CARGO_MANIFEST_DIR"), "/../catalogue.json"));
        let c = catalogue();
        assert!(c.len() > 10);
        let mut slugs = std::collections::HashSet::new();
        for f in &c {
            assert!(!f.paquets.is_empty() && f.paquets.iter().all(|p| paquet_valable(p)), "{}", f.slug);
            assert!(slugs.insert(&f.slug), "{} en double", f.slug);
        }
    }
}
