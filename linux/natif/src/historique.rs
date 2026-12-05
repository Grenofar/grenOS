//! L'historique du presse-papier (todo G31 — 18 novembre), sans GTK : ce
//! qu'on garde, dans quel ordre, et comment on l'affiche. Le programme
//! `grenos-presse-natif` n'y ajoute que la fenêtre et l'écoute.
//!
//! Depuis le 5 décembre, il garde aussi les images et les fichiers copiés :
//! l'historique ne connaît d'un élément que ce que dit `Gardable`.

/// Combien d'éléments on garde : ceux de Windows (25).
pub const TAILLE: usize = 25;
/// Au-delà, on ne garde pas : un texte de cent mille caractères dans
/// l'historique, c'est un fichier collé par erreur, pas une phrase.
pub const TEXTE_MAX: usize = 100_000;

/// Combien d'éléments lourds (des images : 33 Mo pour une capture 4K) on
/// garde au plus parmi les 25 : la liste vit en mémoire toute la session.
pub const LOURDS_MAX: usize = 8;

/// Ce que l'historique doit savoir d'un élément.
pub trait Gardable: PartialEq + Clone {
    /// Vaut-il la peine d'être gardé (pas vide, pas démesuré) ?
    fn gardable(&self) -> bool;
    /// Pèse-t-il lourd en mémoire (une image) ?
    fn lourd(&self) -> bool {
        false
    }
}

impl Gardable for String {
    fn gardable(&self) -> bool {
        !self.trim().is_empty() && self.len() <= TEXTE_MAX
    }
}

#[derive(Debug)]
pub struct Historique<T = String> {
    elements: Vec<T>,
}

impl<T> Default for Historique<T> {
    fn default() -> Self {
        Historique { elements: Vec::new() }
    }
}

impl<T: Gardable> Historique<T> {
    /// Ajoute en tête. Un élément déjà présent remonte au lieu d'être doublé ;
    /// un élément vide ou trop long est ignoré. Rend vrai si la liste change.
    pub fn ajouter(&mut self, element: &T) -> bool {
        if !element.gardable() {
            return false;
        }
        if self.elements.first() == Some(element) {
            return false;
        }
        self.elements.retain(|e| e != element);
        self.elements.insert(0, element.clone());
        self.elements.truncate(TAILLE);
        // Trop d'images : la plus ancienne part.
        while self.elements.iter().filter(|e| e.lourd()).count() > LOURDS_MAX {
            if let Some(i) = self.elements.iter().rposition(|e| e.lourd()) {
                self.elements.remove(i);
            }
        }
        true
    }

    pub fn elements(&self) -> &[T] {
        &self.elements
    }

    pub fn vider(&mut self) {
        self.elements.clear();
    }

    pub fn retirer(&mut self, rang: usize) {
        if rang < self.elements.len() {
            self.elements.remove(rang);
        }
    }
}

/// Ce qu'une ligne de la liste montre : les espaces repliés, coupé à `max`
/// caractères (pas octets : « é » ne se coupe pas en deux).
pub fn apercu(texte: &str, max: usize) -> String {
    let replie: String = texte.split_whitespace().collect::<Vec<_>>().join(" ");
    if replie.chars().count() <= max {
        replie
    } else {
        let mut s: String = replie.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn en_tete_sans_doublon() {
        let mut h = Historique::default();
        assert!(h.ajouter(&"a".to_string()));
        assert!(h.ajouter(&"b".to_string()));
        assert!(!h.ajouter(&"b".to_string()));
        assert!(h.ajouter(&"a".to_string()));
        assert_eq!(h.elements(), ["a", "b"]);
    }

    #[test]
    fn ignore_le_vide_et_le_trop_long() {
        let mut h: Historique = Historique::default();
        assert!(!h.ajouter(&"   \n".to_string()));
        assert!(!h.ajouter(&"x".repeat(TEXTE_MAX + 1)));
        assert!(h.elements().is_empty());
    }

    #[test]
    fn vingt_cinq_au_plus() {
        let mut h: Historique = Historique::default();
        for i in 0..40 {
            h.ajouter(&i.to_string());
        }
        assert_eq!(h.elements().len(), TAILLE);
        assert_eq!(h.elements()[0], "39");
        h.retirer(0);
        assert_eq!(h.elements()[0], "38");
        h.vider();
        assert!(h.elements().is_empty());
    }

    #[derive(Clone, PartialEq, Debug)]
    enum E {
        Texte(u32),
        Image(u32),
    }
    impl Gardable for E {
        fn gardable(&self) -> bool {
            true
        }
        fn lourd(&self) -> bool {
            matches!(self, E::Image(_))
        }
    }

    #[test]
    fn pas_trop_d_images() {
        let mut h = Historique::default();
        h.ajouter(&E::Texte(0));
        for i in 0..12 {
            h.ajouter(&E::Image(i));
        }
        h.ajouter(&E::Texte(1));
        assert_eq!(h.elements().iter().filter(|e| e.lourd()).count(), LOURDS_MAX);
        // Les plus récentes restent, les textes aussi.
        assert_eq!(h.elements()[0], E::Texte(1));
        assert_eq!(h.elements()[1], E::Image(11));
        assert_eq!(h.elements().last(), Some(&E::Texte(0)));
    }

    #[test]
    fn apercus() {
        assert_eq!(apercu("  une\n  ligne  ", 40), "une ligne");
        assert_eq!(apercu("éééééé", 4), "ééé…");
    }
}
