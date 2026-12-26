//! Les couleurs et la feuille de style communes, lues dans
//! /usr/share/grenos/style (nuit.css, jour.css, accents.txt, modele.css).
//!
//! Ces fichiers sont l'unique endroit où vivent les deux palettes, les six
//! accents et la feuille GTK de tout le système (jusqu'au 10 décembre, dans
//! `grenosui.py`). Recopier ces valeurs ici en ferait deux exemplaires, et le
//! jour où l'un change, la barre n'aurait plus la couleur des Réglages —
//! exactement le défaut « même application, deux visages » que Grenofar a
//! déjà relevé. Ils sont donc embarqués à la compilation (`include_str!`) ;
//! les tests ci-dessous cassent la construction si on ne les lit plus.

use std::collections::BTreeMap;

const NUIT: &str = include_str!("../../config/includes.chroot/usr/share/grenos/style/nuit.css");
const JOUR: &str = include_str!("../../config/includes.chroot/usr/share/grenos/style/jour.css");
const ACCENTS: &str = include_str!("../../config/includes.chroot/usr/share/grenos/style/accents.txt");
const MODELE: &str = include_str!("../../config/includes.chroot/usr/share/grenos/style/modele.css");

/// Une palette : le nom de rôle (« fond », « accent »…) et sa valeur CSS.
pub type Palette = BTreeMap<String, String>;

/// Les lignes `@define-color fond #07080d;` d'une palette.
fn dictionnaire(texte: &str) -> Palette {
    texte.lines().filter_map(|l| {
        let (nom, valeur) = l.trim().strip_prefix("@define-color ")?.split_once(' ')?;
        Some((nom.to_string(), valeur.trim().trim_end_matches(';').trim().to_string()))
    }).collect()
}

/// `violet #a #b #c #d` : accent, clair, sombre, second.
fn accents() -> BTreeMap<String, [String; 4]> {
    ACCENTS.lines().filter(|l| !l.trim_start().starts_with('#')).filter_map(|l| {
        let m: Vec<&str> = l.split_whitespace().collect();
        (m.len() == 5).then(|| (m[0].to_string(), [m[1].into(), m[2].into(), m[3].into(), m[4].into()]))
    }).collect()
}

/// La feuille de style GTK du système.
pub fn modele() -> &'static str {
    MODELE
}

/// Un réglage de `~/.config/grenos`, vide s'il n'existe pas.
pub fn reglage(nom: &str) -> String {
    std::fs::read_to_string(crate::reglages().join(nom)).map(|t| t.trim().to_string()).unwrap_or_default()
}

/// La palette du moment : nuit par défaut, jour si choisi, et l'accent.
pub fn palette() -> Palette {
    palette_pour(&reglage("theme"), &reglage("accent"))
}

pub fn palette_pour(theme: &str, accent: &str) -> Palette {
    let mut base = dictionnaire(if theme == "jour" { JOUR } else { NUIT });
    if let Some([a, clair, sombre, second]) = accents().get(accent) {
        base.insert("accent".into(), a.clone());
        base.insert("accent-clair".into(), clair.clone());
        base.insert("accent-sombre".into(), sombre.clone());
        // L'accent d'un TEXTE : clair la nuit, sombre le jour. Le clair sur la
        // barre de jour, blanche, ne se lisait pas (25 décembre).
        base.insert("accent-texte".into(), if theme == "jour" { sombre } else { clair }.clone());
        base.insert("second".into(), second.clone());
    }
    base
}

/// Le nom d'une icône de la barre (son, réseau) pour le thème du moment.
///
/// 11 décembre, Grenofar : « en mode jour on peut pas voir le logo son et
/// wifi ethernet ». Ces icônes sont dessinées en clair pour la barre de nuit ;
/// sur la barre de jour, claire elle aussi, elles disparaissaient. `icones.py`
/// en dessine donc une variante sombre, du même nom suivi de « -jour ».
pub fn icone_du_moment(nom: &str) -> String {
    icone_pour(&reglage("theme"), nom)
}

pub fn icone_pour(theme: &str, nom: &str) -> String {
    let nom = nom.strip_suffix("-jour").unwrap_or(nom);
    if theme == "jour" { format!("{nom}-jour") } else { nom.to_string() }
}

/// Les `@define-color` qui précèdent toute feuille.
pub fn entete(couleurs: &Palette) -> String {
    couleurs.iter().map(|(n, v)| format!("@define-color {n} {v};\n")).collect()
}

/// Une couleur « #rrggbb » en trois flottants, pour dessiner au cairo.
pub fn rgb(hex: &str) -> Option<(f64, f64, f64)> {
    let h = hex.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|x| x as f64 / 255.0);
    Some((v(0)?, v(2)?, v(4)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_palettes_se_lisent() {
        let nuit = palette_pour("nuit", "");
        assert_eq!(nuit.get("fond").map(String::as_str), Some("#07080d"));
        assert!(nuit.len() >= 15, "palette nuit incomplète : {nuit:?}");
        let jour = palette_pour("jour", "");
        assert_eq!(jour.get("fond").map(String::as_str), Some("#f3f6fc"));
        assert_eq!(jour.len(), nuit.len());
    }

    #[test]
    fn les_accents_s_appliquent() {
        assert_eq!(accents().len(), 6);
        let violet = palette_pour("nuit", "violet");
        assert_eq!(violet.get("accent").map(String::as_str), Some("#7c5cff"));
        assert_eq!(violet.get("second").map(String::as_str), Some("#22d3ee"));
        // Un texte à la couleur de l'accent se lit le jour comme la nuit.
        let texte = |theme: &str, accent: &str| palette_pour(theme, accent).get("accent-texte").cloned().unwrap_or_default();
        assert_eq!((texte("nuit", "bleu").as_str(), texte("jour", "bleu").as_str()), ("#7cb0ff", "#1d4ed8"));
        assert!(!texte("nuit", "").is_empty() && !texte("jour", "").is_empty());
    }

    #[test]
    fn la_feuille_se_lit() {
        let m = modele();
        assert!(m.contains("menuitem"), "modele.css illisible");
        assert!(m.contains(".avatar"));
    }

    #[test]
    fn les_icones_de_la_barre_suivent_le_jour() {
        assert_eq!(icone_pour("jour", "grenos-son"), "grenos-son-jour");
        assert_eq!(icone_pour("jour", "grenos-son-jour"), "grenos-son-jour");
        assert_eq!(icone_pour("nuit", "grenos-reseau-cable-jour"), "grenos-reseau-cable");
        assert_eq!(icone_pour("", "grenos-reseau-wifi-3"), "grenos-reseau-wifi-3");
    }

    #[test]
    fn rgb_lit_l_hexa() {
        assert_eq!(rgb("#ff0000"), Some((1.0, 0.0, 0.0)));
        assert_eq!(rgb("rgba(0,0,0,1)"), None);
    }
}
