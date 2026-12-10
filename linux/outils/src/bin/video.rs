//! /usr/lib/grenos/grenos-video — voir src/video.rs. Rend TOUJOURS 0.
use outils::video;
use std::path::Path;

fn dire(phrase: &str) {
    if let Ok(mut port) = std::fs::OpenOptions::new().write(true).open("/dev/ttyS0") {
        use std::io::Write;
        let _ = writeln!(port, "grenos: {phrase}");
    }
}

fn main() {
    let dossier = Path::new(video::FICHIER_PREFS).parent().unwrap_or(Path::new("/"));
    if !dossier.is_dir() {
        // Pas de Firefox : personne à qui parler, et créer le dossier le
        // ferait appartenir à deux paquets.
        return dire(&format!("video : {} absent, Firefox n est pas installe", dossier.display()));
    }
    let (familles, detail) = video::profils_materiels();
    let (prefs, verdict) = video::decision(familles.as_ref());
    if let Err(e) = outils::commun::ecrire(video::FICHIER_PREFS, &video::texte_du_fichier(familles.as_ref(), &detail, &prefs, &verdict), 0o644) {
        return dire(&format!("video : ECHEC d ecriture de {} ({e})", video::FICHIER_PREFS));
    }
    let vu = match &familles {
        None => "vainfo n a pas repondu".to_string(),
        Some(f) if f.is_empty() => "aucun decodage materiel".into(),
        Some(f) => format!("decode en materiel : {}", f.iter().cloned().collect::<Vec<_>>().join(" ")),
    };
    dire(&format!("video : {vu} ({detail})"));
    dire(&format!("video : {verdict}"));
    dire(&format!("video : {} preference(s) posee(s) dans {}", prefs.len(), video::FICHIER_PREFS));
}
