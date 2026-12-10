//! LES APERÇUS GARDÉS (10 décembre). Grenofar : « ya des apps où on peut
//! pas voir leur aperçu : Claude et GrenLaunch fonctionnent, mais pas Steam
//! et War Robots ».
//!
//! Un aperçu se lit sur l'écran (GetImage, `Ecran::apercu`) : une fenêtre
//! RÉDUITE n'a plus rien à montrer. Or Steam vit réduit dans sa zone d'état,
//! et un jeu en plein écran (War Robots, Unity sous Proton) se réduit dès
//! qu'il perd la main — au moment même où l'on ouvre Alt+Tab ailleurs. Il ne
//! restait que leur icône.
//!
//! On garde donc la DERNIÈRE image vue de chaque fenêtre, petite (480 px de
//! large), dans un dossier en mémoire de la session
//! (`$XDG_RUNTIME_DIR/grenos-apercus/<xid>`) : la barre y range celle de la
//! fenêtre active de temps en temps, Alt+Tab et la bulle du dock celles
//! qu'ils lisent. Quand une fenêtre n'a rien à montrer, on montre ce qu'elle
//! montrait. Le fichier : largeur et hauteur (u32 petit-boutiste), puis les
//! pixels RGBA. Rien ne sort de la session ; tout disparaît à la déconnexion.

use std::path::PathBuf;

/// La largeur gardée : de quoi remplir une grande carte d'Alt+Tab.
pub const LARGEUR: u32 = 480;

fn dossier() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(format!("/tmp/grenos-{}", unsafe { libc::getuid() })));
    base.join("grenos-apercus")
}

fn chemin(xid: u32) -> PathBuf {
    dossier().join(format!("{xid:x}"))
}

/// Coder une image (largeur, hauteur, RGBA) pour le fichier.
pub fn coder(rgba: &[u8], l: u32, h: u32) -> Option<Vec<u8>> {
    if l == 0 || h == 0 || rgba.len() != (l as usize) * (h as usize) * 4 {
        return None;
    }
    let mut v = Vec::with_capacity(8 + rgba.len());
    v.extend_from_slice(&l.to_le_bytes());
    v.extend_from_slice(&h.to_le_bytes());
    v.extend_from_slice(rgba);
    Some(v)
}

/// L'inverse de `coder` ; `None` pour un fichier tronqué ou étranger.
pub fn decoder(octets: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let l = u32::from_le_bytes(octets.get(0..4)?.try_into().ok()?);
    let h = u32::from_le_bytes(octets.get(4..8)?.try_into().ok()?);
    if l == 0 || h == 0 || l > 4096 || h > 4096 {
        return None;
    }
    let pixels = octets.get(8..)?;
    (pixels.len() == (l as usize) * (h as usize) * 4).then(|| (pixels.to_vec(), l, h))
}

/// Une image (RGBA) toute noire, ou presque : moins d'un point sur cent
/// qui ne le soit pas.
pub fn toute_noire(rgba: &[u8]) -> bool {
    let points = rgba.len() / 4;
    let clairs = rgba.chunks_exact(4).filter(|p| p[0].max(p[1]).max(p[2]) > 12).count();
    points == 0 || clairs * 100 < points
}

/// Ranger la dernière image vue d'une fenêtre (écrite à côté, puis renommée :
/// un lecteur ne voit jamais un fichier à moitié écrit).
pub fn garder(xid: u32, rgba: &[u8], l: u32, h: u32) {
    let Some(octets) = coder(rgba, l, h) else { return };
    let d = dossier();
    if std::fs::create_dir_all(&d).is_err() {
        return;
    }
    let tmp = d.join(format!(".{xid:x}.{}", std::process::id()));
    if std::fs::write(&tmp, octets).is_ok() {
        let _ = std::fs::rename(&tmp, chemin(xid));
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// La dernière image gardée d'une fenêtre.
pub fn relire(xid: u32) -> Option<(Vec<u8>, u32, u32)> {
    decoder(&std::fs::read(chemin(xid)).ok()?)
}

/// Oublier les fenêtres fermées (un xid peut resservir).
pub fn oublier_sauf(vivantes: &[u32]) {
    let Ok(entrees) = std::fs::read_dir(dossier()) else { return };
    for e in entrees.flatten() {
        let nom = e.file_name().to_string_lossy().into_owned();
        let garde = u32::from_str_radix(&nom, 16).is_ok_and(|x| vivantes.contains(&x));
        if !garde {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn aller_retour() {
        let px = vec![7u8; 3 * 2 * 4];
        let o = coder(&px, 3, 2).unwrap();
        assert_eq!(decoder(&o), Some((px, 3, 2)));
    }

    #[test]
    fn le_noir_n_est_pas_une_image() {
        assert!(toute_noire(&[0, 0, 0, 255].repeat(100)));
        let mut px = [0, 0, 0, 255].repeat(100);
        px[0..4].copy_from_slice(&[200, 200, 200, 255]);
        px[4..8].copy_from_slice(&[0, 90, 0, 255]);
        assert!(!toute_noire(&px));
    }

    #[test]
    fn refuse_le_tronque_et_l_absurde() {
        assert_eq!(coder(&[0; 5], 3, 2), None);
        let mut o = coder(&[1; 24], 3, 2).unwrap();
        o.pop();
        assert_eq!(decoder(&o), None);
        assert_eq!(decoder(&[0, 0, 0, 0, 1, 0, 0, 0]), None);
        assert_eq!(decoder(&[]), None);
    }
}
