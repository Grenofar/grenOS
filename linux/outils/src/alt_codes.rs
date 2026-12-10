//! grenos-alt-codes — Alt + les chiffres du pavé numérique, comme sous
//! Windows (28 novembre, en Rust le 9 décembre).
//!
//! Grenofar : « ajoute aussi les trucs Alt + des chiffres sur le pavé
//! numérique, comme Windows : Alt+123 accolade ouvrante et 125 fermante ».
//! On garde Alt (celui de gauche) enfoncé, on tape le code sur le pavé, on
//! lâche Alt : le caractère arrive dans la fenêtre active. AltGr n'est pas
//! touché.
//!
//! LES CODES SONT CEUX DE WINDOWS, exactement :
//!   - sans zéro devant (Alt+123) : la page de code OEM — 850 en français,
//!     437 sinon. 32 à 126 : l'ASCII ; puis 130 = é, 135 = ç, 133 = à…
//!   - avec un zéro devant (Alt+0128) : Windows-1252 — 0128 = €, 0233 = é ;
//!   - au-delà de 255, Windows garde le reste de la division par 256 ;
//!   - de 1 à 31, les petits dessins de la page 437 (☺ ♥ ♪…).
//!
//! COMMENT : X nous confie les touches Alt+pavé (GrabKey, Verr Num et Verr
//! Maj allumés ou non) ; chaque chiffre est gardé, et quand Alt est lâché
//! (QueryPointer) le caractère est tapé par xdotool. Entre deux, une fausse
//! touche sans symbole (XTest) passe pendant qu'Alt est tenu : sans elle, VS
//! Code, Firefox et tout ce qui est fait avec Electron verraient « Alt
//! appuyé puis lâché, rien entre les deux » et ouvriraient leur menu.

/// 1 à 31 et 127 : ce que Windows montre (les dessins de la page 437).
const DESSINS: &str = "☺☻♥♦♣♠•◘○◙♂♀♪♫☼►◄↕‼¶§▬↨↑↓→←∟↔▲▼⌂";
const CP437: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";
const CP850: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐└┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}";
/// 128 à 159 de Windows-1252 ; « \0 » : vide (0129, 0141, 0143, 0144, 0157).
const CP1252: &str = "€\0‚ƒ„…†‡ˆ‰Š‹Œ\0Ž\0\0‘’“”•–—˜™š›œ\0žŸ";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Oem {
    Cp850,
    Cp437,
}

/// 850 pour un grenOS en français (comme un Windows français), 437 sinon.
pub fn page_oem() -> Oem {
    let config = std::env::var_os("XDG_CONFIG_HOME").map(std::path::PathBuf::from)
        .unwrap_or_else(|| crate::commun::maison().join(".config"));
    let mut langue = crate::commun::lire(config.join("grenos/langue")).trim().to_string();
    if langue != "en" && langue != "fr" {
        langue = if std::env::var("LANG").unwrap_or_default().starts_with("fr") { "fr".into() } else { "en".into() };
    }
    if langue == "fr" { Oem::Cp850 } else { Oem::Cp437 }
}

/// Le caractère d'un code Alt, ou None s'il n'en donne aucun.
pub fn caractere(chiffres: &str, oem: Oem) -> Option<char> {
    if chiffres.is_empty() || !chiffres.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // Comme Windows : le reste de la division par 256, même pour un très long code.
    let octet = chiffres.bytes().fold(0u32, |n, c| (n * 10 + (c - b'0') as u32) % 256);
    if octet == 0 {
        return None;
    }
    if chiffres.starts_with('0') {
        return match octet {
            9 => Some('\t'),
            10 | 13 => Some('\n'),
            1..=31 => None,
            32..=127 => Some(octet as u8 as char),
            128..=159 => CP1252.chars().nth(octet as usize - 128).filter(|&c| c != '\0'),
            _ => char::from_u32(octet), // 160 à 255 : Latin-1
        };
    }
    match octet {
        1..=31 => DESSINS.chars().nth(octet as usize - 1),
        127 => DESSINS.chars().nth(31),
        32..=126 => Some(octet as u8 as char),
        _ => match oem { Oem::Cp850 => CP850, Oem::Cp437 => CP437 }.chars().nth(octet as usize - 128),
    }
}

/// Garde un chiffre de plus (dix au plus, comme le Python).
pub fn ajouter(chiffres: &str, chiffre: char) -> String {
    let mut s = format!("{chiffres}{chiffre}");
    while s.len() > 10 {
        s.remove(0);
    }
    s
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn les_codes_de_windows() {
        for (code, attendu) in [("123", '{'), ("125", '}'), ("91", '['), ("93", ']'), ("64", '@'), ("92", '\\'),
                                ("124", '|'), ("126", '~'), ("130", 'é'), ("135", 'ç'), ("133", 'à'),
                                ("0128", '€'), ("0233", 'é'), ("1", '☺'), ("3", '♥'), ("127", '⌂'),
                                ("379", '{'), ("0009", '\t'), ("013", '\n')] {
            assert_eq!(caractere(code, Oem::Cp850), Some(attendu), "Alt+{code}");
        }
        assert_eq!(caractere("155", Oem::Cp850), Some('ø'), "850 : ø");
        assert_eq!(caractere("155", Oem::Cp437), Some('¢'), "437 : ¢");
        assert_eq!(caractere("255", Oem::Cp850), Some('\u{a0}'));
        for vide in ["", "0", "256", "0129", "0141", "0157", "05", "a1"] {
            assert_eq!(caractere(vide, Oem::Cp850), None, "Alt+{vide}");
        }
        assert_eq!(CP437.chars().count(), 128);
        assert_eq!(CP850.chars().count(), 128);
        assert_eq!(CP1252.chars().count(), 32);
        assert_eq!(DESSINS.chars().count(), 32);
    }

    #[test]
    fn dix_chiffres_au_plus() {
        let mut s = String::new();
        for c in "123456789012".chars() {
            s = ajouter(&s, c);
        }
        assert_eq!(s, "3456789012");
    }
}
