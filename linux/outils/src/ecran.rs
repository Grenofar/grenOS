//! L'écran : quelles définitions la machine accepte, et laquelle on garde
//! (en Rust le 9 décembre, porté de ecran.py ligne pour ligne).
//!
//! C'est la réponse à « c'est saccadé, et je ne peux pas changer la
//! résolution ». Tout passe par RandR : on lit ce que le pilote propose
//! (définitions et fréquences réelles), on applique, et on note le choix pour
//! le réappliquer à l'ouverture suivante.

use crate::commun::{lire, maison};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub fn choix() -> PathBuf {
    maison().join(".config/grenos/ecran")
}
pub fn propose() -> PathBuf {
    maison().join(".config/grenos/ecran-propose")
}
pub fn tous() -> PathBuf {
    maison().join(".config/grenos/ecrans")
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Mode {
    pub taille: String,
    pub taux: Vec<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Sortie {
    pub nom: String,
    pub actuelle: String,
    pub taux: String,
    pub modes: Vec<Mode>,
    pub principal: bool,
    pub x: i64,
    pub y: i64,
    pub allume: bool,
}

/// L'arrondi de Python (au pair) : 59,5 → 60, 60,5 → 60.
pub fn arrondi(v: f64) -> i64 {
    v.round_ties_even() as i64
}

fn xrandr(arguments: &[&str]) -> Result<String, String> {
    let o = Command::new("xrandr").args(arguments).stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

/// « 2560x1440+2560+0 » dans une ligne d'en-tête : (x, y).
fn place(ligne: &str) -> Option<(i64, i64)> {
    ligne.split_whitespace().find_map(|mot| {
        let (taille, reste) = mot.split_once('+')?;
        let (l, h) = taille.split_once('x')?;
        let (x, y) = reste.split_once('+')?;
        if l.parse::<u32>().is_err() || h.parse::<u32>().is_err() {
            return None;
        }
        Some((x.parse().ok()?, y.parse().ok()?))
    })
}

fn est_taille(m: &str) -> bool {
    m.split_once('x').is_some_and(|(l, h)| !l.is_empty() && !h.is_empty() && l.chars().all(|c| c.is_ascii_digit()) && h.chars().all(|c| c.is_ascii_digit()))
}

/// La sortie de `xrandr --current` → les écrans branchés, le principal
/// d'abord (les Réglages règlent le premier de la liste).
pub fn lire_sorties(texte: &str) -> Vec<Sortie> {
    let mut trouvees: Vec<Sortie> = Vec::new();
    for ligne in texte.lines() {
        if !ligne.starts_with(char::is_whitespace) {
            let mut mots = ligne.split_whitespace();
            if let (Some(nom), Some("connected")) = (mots.next(), mots.next()) {
                let p = place(ligne);
                trouvees.push(Sortie {
                    nom: nom.into(), actuelle: String::new(), taux: String::new(), modes: Vec::new(),
                    principal: ligne.contains(" connected primary"),
                    x: p.map(|p| p.0).unwrap_or(0), y: p.map(|p| p.1).unwrap_or(0), allume: p.is_some(),
                });
            } else {
                // Un écran débranché : ses modes ne sont pas les nôtres.
                if !ligne.trim().is_empty() && !ligne.starts_with("Screen ") {
                    trouvees.push(Sortie { nom: String::new(), actuelle: String::new(), taux: String::new(), modes: Vec::new(), principal: false, x: 0, y: 0, allume: false });
                }
            }
            continue;
        }
        let mut mots = ligne.split_whitespace();
        let Some(taille) = mots.next().filter(|m| est_taille(m)) else { continue };
        let Some(courante) = trouvees.last_mut() else { continue };
        let mut taux = Vec::new();
        for brut in mots {
            let valeur = brut.trim_end_matches(['*', '+']);
            let marques = &brut[valeur.len()..];
            let bon = valeur.split_once('.').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && a.chars().all(|c| c.is_ascii_digit()) && b.chars().all(|c| c.is_ascii_digit()));
            if !bon {
                continue;
            }
            taux.push(valeur.to_string());
            if marques.contains('*') {
                courante.actuelle = taille.into();
                courante.taux = valeur.into();
            }
        }
        if !taux.is_empty() {
            courante.modes.push(Mode { taille: taille.into(), taux });
        }
    }
    let mut trouvees: Vec<Sortie> = trouvees.into_iter().filter(|s| !s.nom.is_empty()).collect();
    trouvees.sort_by_key(|s| !s.principal);
    trouvees
}

/// Les écrans branchés, leurs définitions et les fréquences de chacune.
/// `--current`, pas `--query` (20 novembre) : `--query` fait relire l'EDID
/// de chaque écran, et le serveur ne répond à rien d'autre pendant ce temps.
pub fn sorties() -> Vec<Sortie> {
    xrandr(&["--current"]).map(|t| lire_sorties(&t)).unwrap_or_default()
}

const MARQUES: [(&str, &str); 29] = [
    ("AOC", "AOC"), ("GSM", "LG"), ("SAM", "Samsung"), ("DEL", "Dell"), ("ACR", "Acer"), ("AUS", "ASUS"),
    ("BNQ", "BenQ"), ("MSI", "MSI"), ("GBT", "Gigabyte"), ("HPN", "HP"), ("HWP", "HP"), ("LEN", "Lenovo"),
    ("PHL", "Philips"), ("VSC", "ViewSonic"), ("IVM", "iiyama"), ("SNY", "Sony"), ("XMI", "Xiaomi"),
    ("AOU", "AOC"), ("CMN", "Innolux"), ("SHP", "Sharp"), ("BOE", "BOE"), ("MEI", "Panasonic"), ("NEC", "NEC"),
    ("EIZ", "EIZO"), ("PNP", "Pixio"), ("KTC", "KTC"), ("HKC", "HKC"), ("MAG", "MAG"), ("SKY", "Skyworth"),
];

/// L'EDID de chaque sortie, lu dans `xrandr --current --verbose`.
pub fn lire_edids(texte: &str) -> BTreeMap<String, Vec<u8>> {
    let (mut edids, mut nom, mut hexa, mut dedans): (BTreeMap<String, Vec<u8>>, Option<String>, String, bool) = (BTreeMap::new(), None, String::new(), false);
    let ranger = |nom: &Option<String>, hexa: &str, edids: &mut BTreeMap<String, Vec<u8>>| {
        if let (Some(n), false) = (nom, hexa.is_empty()) {
            let octets: Option<Vec<u8>> = (0..hexa.len()).step_by(2).map(|i| u8::from_str_radix(&hexa[i..i + 2], 16).ok()).collect();
            if let Some(o) = octets {
                edids.insert(n.clone(), o);
            }
        }
    };
    for ligne in texte.lines() {
        let mut mots = ligne.split_whitespace();
        if !ligne.starts_with(char::is_whitespace) {
            if let (Some(n), Some("connected" | "disconnected")) = (mots.next(), mots.next()) {
                ranger(&nom, &hexa, &mut edids);
                nom = Some(n.into());
                hexa.clear();
                dedans = false;
                continue;
            }
        }
        if ligne.trim() == "EDID:" {
            dedans = true;
            continue;
        }
        if dedans {
            let m = ligne.trim();
            if m.len() == 32 && m.chars().all(|c| c.is_ascii_hexdigit()) {
                hexa.push_str(m);
                continue;
            }
            dedans = false;
        }
    }
    ranger(&nom, &hexa, &mut edids);
    edids
}

pub fn edids() -> BTreeMap<String, Vec<u8>> {
    Command::new("xrandr").args(["--current", "--verbose"]).output()
        .map(|o| lire_edids(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default()
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Edid {
    pub reference: String,
    pub vmax: u32,
}

/// La référence de l'écran et sa fréquence maximale, lues dans son EDID.
pub fn decrire_edid(edid: &[u8]) -> Option<Edid> {
    if edid.len() < 128 || edid[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return None;
    }
    let code = ((edid[8] as u16) << 8) | edid[9] as u16;
    let sigle: String = [10, 5, 0].iter().map(|d| char::from((((code >> d) & 0x1F) + 64) as u8)).collect();
    let (mut nom, mut vmax) = (String::new(), 0u32);
    for i in (54..126).step_by(18) {
        let bloc = &edid[i..i + 18];
        if bloc[0] != 0 || bloc[1] != 0 {
            continue;
        }
        if bloc[3] == 0xFC {
            let brut = &bloc[5..18];
            let fin = brut.iter().position(|&o| o == b'\n').unwrap_or(brut.len());
            nom = String::from_utf8_lossy(&brut[..fin]).trim().to_string();
        } else if bloc[3] == 0xFD {
            // Au-delà de 255 Hz, l'EDID 1.4 ajoute 255 (bit 1 de l'octet 4).
            vmax = bloc[6] as u32 + if bloc[4] & 0x02 != 0 { 255 } else { 0 };
        }
    }
    let marque = MARQUES.iter().find(|(s, _)| *s == sigle).map(|(_, m)| m.to_string()).unwrap_or(sigle);
    let reference = if !nom.is_empty() && nom.to_lowercase().starts_with(&marque.to_lowercase()) {
        nom
    } else {
        format!("{marque} {nom}").trim().to_string()
    };
    Some(Edid { reference, vmax })
}

pub fn surface(taille: &str) -> u64 {
    taille.split_once('x').map(|(l, h)| l.parse::<u64>().unwrap_or(0) * h.parse::<u64>().unwrap_or(0)).unwrap_or(0)
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Limites {
    pub definition: String,
    pub frequence: i64,
}

/// Ce que le pilote a validé : la plus grande définition et la plus haute
/// fréquence (toutes définitions confondues).
pub fn limites(s: &Sortie) -> Limites {
    // max() de Python garde le PREMIER des égaux ; max_by_key de Rust, le dernier.
    let mut plus_grande: Option<&Mode> = None;
    for m in &s.modes {
        if plus_grande.is_none_or(|p| surface(&m.taille) > surface(&p.taille)) {
            plus_grande = Some(m);
        }
    }
    let taux: Vec<f64> = s.modes.iter().flat_map(|m| m.taux.iter().filter_map(|t| t.parse().ok())).collect();
    Limites {
        definition: plus_grande.map(|m| m.taille.clone()).unwrap_or_default(),
        frequence: taux.iter().cloned().fold(None, |a: Option<f64>, t| Some(a.map_or(t, |a| a.max(t)))).map(arrondi).unwrap_or(0),
    }
}

/// Garde ce choix pour la prochaine ouverture de session.
pub fn noter(nom: &str, mode: &str, taux: &str) {
    let _ = crate::commun::ecrire(choix(), &format!("{nom}\n{mode}\n{taux}\n"), 0o644);
}

/// Change la définition ; `garder` la note pour la prochaine ouverture.
/// Les Réglages passent `garder=false` (20 novembre) : on n'écrit qu'après
/// « Garder » (noter), comme Windows.
pub fn appliquer(nom: &str, taille: &str, taux: &str, garder: bool) -> String {
    let mut c = vec!["--output", nom, "--mode", taille];
    if !taux.is_empty() {
        c.extend(["--rate", taux]);
    }
    match xrandr(&c) {
        Ok(_) => {
            if garder {
                noter(nom, taille, taux);
            }
            String::new()
        }
        Err(e) if e.is_empty() => "Le pilote a refusé cette définition.".into(),
        Err(e) => e,
    }
}

/// Crée une définition que le pilote ne proposait pas (calculée par cvt),
/// l'ajoute à la sortie et l'essaie. Rendu : (refus ou "", étiquette).
pub fn essayer_mode(nom: &str, largeur: u32, hauteur: u32, taux: f64, garder: bool) -> (String, String) {
    let Ok(o) = Command::new("cvt").args([largeur.to_string(), hauteur.to_string(), (taux as i64).to_string()]).output() else {
        return ("L'outil de calcul des définitions (cvt) est absent.".into(), String::new());
    };
    if !o.status.success() {
        return ("L'outil de calcul des définitions (cvt) est absent.".into(), String::new());
    }
    let calcul = String::from_utf8_lossy(&o.stdout);
    let ligne = calcul.lines().filter_map(|l| l.trim().strip_prefix("Modeline")).last().map(|l| l.trim().to_string()).unwrap_or_default();
    if ligne.is_empty() {
        return ("Cette définition n'a pas pu être calculée.".into(), String::new());
    }
    let morceaux: Vec<String> = ligne.replace('"', " ").split_whitespace().map(String::from).collect();
    let Some(etiquette) = morceaux.first().cloned() else {
        return ("Cette définition n'a pas pu être lue.".into(), String::new());
    };
    // `--newmode` échoue si la définition existe déjà : ce n'est pas une erreur.
    let mut nouveau = vec!["--newmode".to_string()];
    nouveau.extend(morceaux.iter().cloned());
    let _ = Command::new("xrandr").args(&nouveau).output();
    if let Err(e) = xrandr(&["--addmode", nom, &etiquette]) {
        return (if e.is_empty() { "L'écran a refusé cette définition. Son pilote ne la permet pas.".into() } else { e }, String::new());
    }
    if let Err(e) = xrandr(&["--output", nom, "--mode", &etiquette]) {
        return (if e.is_empty() { "L'écran a refusé de passer à cette définition.".into() } else { e }, String::new());
    }
    if garder {
        noter(nom, &etiquette, "");
    }
    (String::new(), etiquette)
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Proposition {
    pub nom: String,
    pub taille: String,
    pub brut: String,
    pub arrondi: i64,
}

/// La plus haute fréquence ANNONCÉE par l'écran principal à sa définition
/// actuelle, si elle dépasse l'actuelle de plus de 5 Hz (20 novembre :
/// Grenofar, « mon écran est à 300 Hz », et grenOS démarrait à 60).
pub fn meilleure_frequence_de(liste: &[Sortie]) -> Option<Proposition> {
    let ecran = liste.first()?;
    if ecran.actuelle.is_empty() {
        return None;
    }
    let mode = ecran.modes.iter().find(|m| m.taille == ecran.actuelle)?;
    let mut meilleur: Option<(&String, f64)> = None;
    for t in &mode.taux {
        let v: f64 = t.parse().ok()?;
        if meilleur.is_none_or(|(_, m)| v > m) {
            meilleur = Some((t, v));
        }
    }
    let (brut, valeur) = meilleur?;
    let actuel: f64 = if ecran.taux.is_empty() { 0.0 } else { ecran.taux.parse().ok()? };
    if valeur <= actuel + 5.0 {
        return None;
    }
    Some(Proposition { nom: ecran.nom.clone(), taille: ecran.actuelle.clone(), brut: brut.clone(), arrondi: arrondi(valeur) })
}

pub fn meilleure_frequence() -> Option<Proposition> {
    meilleure_frequence_de(&sorties())
}

pub fn deja_propose() -> bool {
    propose().exists()
}

pub fn noter_proposition(p: &Proposition) {
    let _ = crate::commun::ecrire(propose(), &format!("{} {} {}\n", p.nom, p.taille, p.brut), 0o644);
}

/// Garde l'état de TOUS les écrans allumés (21 novembre) : une ligne par
/// écran, « nom définition fréquence x y principal(0/1) ».
pub fn lignes_de_tout(liste: &[Sortie]) -> Vec<String> {
    liste.iter().filter(|s| s.allume && !s.actuelle.is_empty()).map(|s| {
        format!("{} {} {} {} {} {}", s.nom, s.actuelle, if s.taux.is_empty() { "-" } else { &s.taux }, s.x, s.y, if s.principal { 1 } else { 0 })
    }).collect()
}

pub fn noter_tout() -> String {
    let lignes = lignes_de_tout(&sorties());
    if lignes.is_empty() {
        return String::new();
    }
    let chemin = tous();
    let mut tmp = chemin.as_os_str().to_owned();
    tmp.push(".tmp");
    let _ = crate::commun::ecrire(&tmp, &format!("{}\n", lignes.join("\n")), 0o644).and_then(|_| std::fs::rename(&tmp, &chemin));
    String::new()
}

/// {nom: (définition, fréquence)} de chaque écran allumé, tel qu'il est.
pub fn instantane() -> BTreeMap<String, (String, String)> {
    sorties().into_iter().filter(|s| s.allume && !s.actuelle.is_empty() && !s.taux.is_empty())
        .map(|s| (s.nom, (s.actuelle, s.taux))).collect()
}

/// Après arandr, remet la fréquence de chaque écran resté à la MÊME
/// définition (23 novembre : arandr applique `--mode` sans `--rate`, et X
/// prenait 60 Hz). Rendu : les écrans remis.
pub fn remettre_frequences(avant: &BTreeMap<String, (String, String)>) -> Vec<String> {
    let mut remis = Vec::new();
    for s in sorties() {
        let Some((mode, taux)) = avant.get(&s.nom) else { continue };
        if !s.allume || s.actuelle != *mode {
            continue;
        }
        let (Ok(actuel), Ok(voulu)) = (if s.taux.is_empty() { Ok(0.0) } else { s.taux.parse::<f64>() }, taux.parse::<f64>()) else { continue };
        if (actuel - voulu).abs() < 0.5 {
            continue;
        }
        if xrandr(&["--output", &s.nom, "--mode", mode, "--rate", taux]).is_ok() {
            remis.push(format!("{} {taux} Hz", s.nom));
        }
    }
    remis
}

/// La commande xrandr qui remet une disposition gardée.
pub fn commande_disposition(lignes: &[String], branches: &[String], places: bool) -> Vec<String> {
    let mut c = vec!["xrandr".to_string()];
    for ligne in lignes {
        let m: Vec<&str> = ligne.split_whitespace().collect();
        if m.len() < 6 || !branches.iter().any(|b| b == m[0]) {
            continue;
        }
        c.extend(["--output", m[0], "--mode", m[1]].map(String::from));
        if m[2] != "-" {
            c.extend(["--rate".to_string(), m[2].to_string()]);
        }
        if places {
            c.extend(["--pos".to_string(), format!("{}x{}", m[3], m[4])]);
        }
        if m[5] == "1" {
            c.push("--primary".into());
        }
    }
    c
}

/// Réapplique ce qui a été gardé, à l'ouverture de la session : d'abord la
/// disposition de tous les écrans ; un écran débranché depuis est sauté ; si
/// le pilote refuse les places, au moins définitions et fréquences. Sans
/// disposition gardée : l'ancien choix d'un seul écran.
pub fn restaurer() -> String {
    let lignes: Vec<String> = lire(tous()).lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
    if !lignes.is_empty() {
        let branches: Vec<String> = sorties().into_iter().map(|s| s.nom).collect();
        for places in [true, false] {
            let c = commande_disposition(&lignes, &branches, places);
            if c.len() == 1 {
                return String::new();
            }
            if Command::new(&c[0]).args(&c[1..]).output().is_ok_and(|o| o.status.success()) {
                return String::new();
            }
        }
        return "La disposition gardée n'a pas pu être remise.".into();
    }
    let texte = lire(choix());
    let l: Vec<&str> = texte.lines().map(str::trim).collect();
    if l.len() < 2 || l[0].is_empty() || l[1].is_empty() {
        return String::new();
    }
    appliquer(l[0], l[1], l.get(2).copied().unwrap_or(""), true)
}

/// Les fréquences qu'on propose en plus de celles que le pilote annonce.
pub const FREQUENCES_USUELLES: [i64; 11] = [60, 75, 90, 100, 120, 144, 165, 180, 200, 240, 360];

/// Ce que le menu doit offrir pour une définition : (arrondi, valeur brute,
/// annoncée par le pilote), croissant. Jamais au-dessus de ce que l'écran
/// annonce (20 novembre : 360 Hz sur un écran de 300 coupait le signal).
pub fn frequences_proposees(annonces: &[String]) -> Vec<(i64, String, bool)> {
    frequences_proposees_avec(annonces, &FREQUENCES_USUELLES)
}

/// La même chose, avec ses propres fréquences « usuelles » (les Réglages
/// passent une liste vide : seulement ce que l'écran annonce, 21 novembre).
pub fn frequences_proposees_avec(annonces: &[String], usuelles: &[i64]) -> Vec<(i64, String, bool)> {
    let (mut trouvees, mut deja): (Vec<(i64, String, bool)>, Vec<i64>) = (Vec::new(), Vec::new());
    for brut in annonces {
        let Ok(v) = brut.parse::<f64>() else { continue };
        let a = arrondi(v);
        if deja.contains(&a) {
            continue; // 59.94 et 60.00 : une seule ligne « 60 Hz »
        }
        deja.push(a);
        trouvees.push((a, brut.clone(), true));
    }
    let plafond = deja.iter().max().copied();
    for &u in usuelles {
        if !deja.contains(&u) && plafond.is_none_or(|p| u < p) {
            trouvees.push((u, u.to_string(), false));
        }
    }
    trouvees.sort_by_key(|e| e.0);
    trouvees
}

#[cfg(test)]
mod essais {
    use super::*;

    const XRANDR: &str = "Screen 0: minimum 8 x 8, current 5120 x 1440, maximum 32767 x 32767
HDMI-0 disconnected (normal left inverted right x axis y axis)
DP-0 connected 2560x1440+2560+0 (normal left inverted right x axis y axis) 597mm x 336mm
   2560x1440     59.95 +  299.56*  239.97   143.97
   1920x1080     60.00    59.94
DP-2 connected primary 2560x1440+0+0 (normal left inverted right x axis y axis) 597mm x 336mm
   2560x1440     59.95*+ 143.97
   1280x720      60.00
";

    #[test]
    fn les_ecrans_et_leurs_frequences() {
        let s = lire_sorties(XRANDR);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].nom, "DP-2", "le principal d'abord");
        assert!(s[0].principal && s[0].allume && s[0].x == 0);
        assert_eq!((s[1].nom.as_str(), s[1].actuelle.as_str(), s[1].taux.as_str(), s[1].x), ("DP-0", "2560x1440", "299.56", 2560));
        assert_eq!(s[1].modes[0].taux, ["59.95", "299.56", "239.97", "143.97"]);
        assert_eq!(limites(&s[1]), Limites { definition: "2560x1440".into(), frequence: 300 });
        assert_eq!(lignes_de_tout(&s), ["DP-2 2560x1440 59.95 0 0 1", "DP-0 2560x1440 299.56 2560 0 0"]);
        let p = meilleure_frequence_de(&s).unwrap();
        assert_eq!((p.nom.as_str(), p.brut.as_str(), p.arrondi), ("DP-2", "143.97", 144));
    }

    #[test]
    fn les_frequences_proposees() {
        let f = frequences_proposees(&["59.94".into(), "60.00".into(), "143.97".into()]);
        assert_eq!(f.iter().map(|e| e.0).collect::<Vec<_>>(), [60, 75, 90, 100, 120, 144]);
        assert!(f.iter().find(|e| e.0 == 144).unwrap().2 && !f.iter().find(|e| e.0 == 75).unwrap().2);
        assert_eq!(arrondi(59.5), 60);
        assert_eq!(arrondi(60.5), 60, "comme round() de Python");
    }

    #[test]
    fn la_disposition_gardee() {
        let lignes = vec!["DP-2 2560x1440 59.95 0 0 1".to_string(), "DP-0 2560x1440 299.56 2560 0 0".to_string(), "HDMI-0 1920x1080 - 0 0 0".to_string()];
        let branches = vec!["DP-2".to_string(), "DP-0".to_string()];
        assert_eq!(commande_disposition(&lignes, &branches, true).join(" "),
                   "xrandr --output DP-2 --mode 2560x1440 --rate 59.95 --pos 0x0 --primary --output DP-0 --mode 2560x1440 --rate 299.56 --pos 2560x0");
        assert!(!commande_disposition(&lignes, &branches, false).contains(&"--pos".to_string()));
    }

    #[test]
    fn l_edid() {
        let mut e = vec![0u8; 128];
        e[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        // « AOC » : A=1, O=15, C=3 → 0b00001_01111_00011
        let code: u16 = (1 << 10) | (15 << 5) | 3;
        e[8] = (code >> 8) as u8;
        e[9] = code as u8;
        e[54 + 3] = 0xFC;
        e[54 + 5..54 + 18].copy_from_slice(b"Q27G3XMN\n    ");
        e[72 + 3] = 0xFD;
        e[72 + 4] = 0x02;
        e[72 + 6] = 45;
        assert_eq!(decrire_edid(&e), Some(Edid { reference: "AOC Q27G3XMN".into(), vmax: 300 }));
        assert_eq!(decrire_edid(&e[..100]), None);
    }
}
