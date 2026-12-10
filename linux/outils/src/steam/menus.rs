//! grenos-steam-menus — les menus de Steam ouvrent ce qu'on y choisit
//! (4 décembre, en Rust le 9 décembre).
//!
//! Grenofar : « quand je clique sur propriété ça fait rien ». Clic droit sur
//! un jeu, « Properties… » : le menu se ferme, Steam ne crée même pas la
//! fenêtre. Défaut connu de Steam sous Linux (steam-for-linux #13711) ; le
//! remède de Valve, Paramètres › Interface › « Enable context menu focus
//! compatibility mode », est rangé dans le localStorage de l'interface de
//! Steam, une base LevelDB, sous la clé
//!     _https://steamloopback.host \x00 \x01 EnableContextMenuBlurDelay3
//! et la valeur \x01 true (\x01 : texte en Latin-1).
//!
//! CE PROGRAMME ajoute ce même lot à la fin du journal de la base, au format
//! de LevelDB (blocs de 32 Kio, CRC32C masqué, numéro de séquence suivant le
//! dernier), et rien d'autre. Seulement : Steam FERMÉ, le verrou LOCK de la
//! base libre ; UNE FOIS (~/.local/state/grenos/steam-menus) ; si la clé n'y
//! est pas déjà (« true » ou « false », c'est le choix de la personne) ; le
//! journal d'avant copié dans ~/.local/state/grenos/steam-menus-avant/.
//! Vérifié sur la vraie base de Grenofar (4 décembre) : le journal récrit à
//! l'octet près, et Steam relancé affiche le mode activé.

use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::io::AsRawFd;
use std::path::Path;

pub const BASE: &str = "config/htmlcache/Default/Local Storage/leveldb";
pub const ETAT: &str = ".local/state/grenos/steam-menus";
pub const AVANT: &str = ".local/state/grenos/steam-menus-avant";
pub const CLE: &[u8] = b"_https://steamloopback.host\x00\x01EnableContextMenuBlurDelay3";
pub const VALEUR: &[u8] = b"\x01true";
pub const BLOC: usize = 32768;
pub const ENTETE: usize = 7; // crc (4), longueur (2), type (1)
pub const PLEIN: u8 = 1;
pub const PREMIER: u8 = 2;
pub const MILIEU: u8 = 3;
pub const DERNIER: u8 = 4;

const fn table_crc32c() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0x82F6_3B78 } else { c >> 1 };
            k += 1;
        }
        table[n] = c;
        n += 1;
    }
    table
}

const TABLE: [u32; 256] = table_crc32c();

pub fn crc32c(donnees: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &o in donnees {
        crc = TABLE[((crc ^ o as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

/// Le CRC tel que LevelDB l'écrit (util/crc32c.h, Mask).
pub fn masquer(crc: u32) -> u32 {
    crc.rotate_right(15).wrapping_add(0xA282_EAD8)
}

pub fn varint(mut nombre: u64) -> Vec<u8> {
    let mut sortie = Vec::new();
    while nombre >= 0x80 {
        sortie.push((nombre as u8 & 0x7F) | 0x80);
        nombre >>= 7;
    }
    sortie.push(nombre as u8);
    sortie
}

pub fn lire_varint(donnees: &[u8], mut i: usize) -> Result<(u64, usize), String> {
    let (mut nombre, mut decalage) = (0u64, 0u32);
    loop {
        let &octet = donnees.get(i).ok_or("varint coupé")?;
        i += 1;
        if decalage > 63 {
            return Err("varint trop long".into());
        }
        nombre |= ((octet & 0x7F) as u64) << decalage;
        decalage += 7;
        if octet < 0x80 {
            return Ok((nombre, i));
        }
    }
}

/// Les enregistrements d'un fichier au format journal de LevelDB (.log ou
/// MANIFEST), fragments recollés. Err sur un CRC faux ou un fichier coupé :
/// on ne touche pas à ce qu'on ne lit pas entièrement.
pub fn enregistrements(donnees: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let (mut sortie, mut morceau, mut i): (Vec<Vec<u8>>, Option<Vec<u8>>, usize) = (Vec::new(), None, 0);
    while i < donnees.len() {
        let reste = BLOC - i % BLOC;
        if reste < ENTETE {
            i += reste; // la fin d'un bloc, bourrée de zéros
            continue;
        }
        if i + ENTETE > donnees.len() {
            return Err("en-tête coupé".into());
        }
        let crc = u32::from_le_bytes(donnees[i..i + 4].try_into().unwrap());
        let longueur = u16::from_le_bytes(donnees[i + 4..i + 6].try_into().unwrap()) as usize;
        let genre = donnees[i + 6];
        if genre == 0 && longueur == 0 && crc == 0 {
            // Des zéros préalloués : LevelDB sauterait au bloc suivant, et un
            // ajout posé juste après ne serait jamais lu. On n'y touche pas.
            return Err("journal bourré de zéros".into());
        }
        let corps = donnees.get(i + ENTETE..i + ENTETE + longueur).ok_or("enregistrement coupé")?;
        if ENTETE + longueur > reste {
            return Err("enregistrement coupé".into());
        }
        let mut c = vec![genre];
        c.extend_from_slice(corps);
        if masquer(crc32c(&c)) != crc {
            return Err(format!("CRC faux à l'octet {i}"));
        }
        i += ENTETE + longueur;
        match (genre, morceau.as_mut()) {
            (PLEIN, _) => sortie.push(corps.to_vec()),
            (PREMIER, _) => morceau = Some(corps.to_vec()),
            (MILIEU, Some(m)) => m.extend_from_slice(corps),
            (DERNIER, Some(m)) => {
                m.extend_from_slice(corps);
                sortie.push(morceau.take().unwrap_or_default());
            }
            _ => return Err(format!("fragment inattendu (type {genre})")),
        }
    }
    Ok(sortie)
}

/// Un WriteBatch de LevelDB : séquence (8), nombre (4), puis des Put.
pub fn lot(sequence: u64, cles_valeurs: &[(&[u8], &[u8])]) -> Vec<u8> {
    let mut corps = sequence.to_le_bytes().to_vec();
    corps.extend_from_slice(&(cles_valeurs.len() as u32).to_le_bytes());
    for (cle, valeur) in cles_valeurs {
        corps.push(1);
        corps.extend(varint(cle.len() as u64));
        corps.extend_from_slice(cle);
        corps.extend(varint(valeur.len() as u64));
        corps.extend_from_slice(valeur);
    }
    corps
}

pub type Operation = (u8, Vec<u8>, Vec<u8>);

/// (séquence, nombre, [(type, clé, valeur)]) d'un WriteBatch.
pub fn contenu_lot(corps: &[u8]) -> Result<(u64, u32, Vec<Operation>), String> {
    if corps.len() < 12 {
        return Err("lot trop court".into());
    }
    let sequence = u64::from_le_bytes(corps[..8].try_into().unwrap());
    let nombre = u32::from_le_bytes(corps[8..12].try_into().unwrap());
    let (mut i, mut operations) = (12, Vec::new());
    let tranche = |d: usize, n: u64| -> Result<Vec<u8>, String> {
        corps.get(d..d + n as usize).map(<[u8]>::to_vec).ok_or_else(|| "lot coupé".into())
    };
    for _ in 0..nombre {
        let &genre = corps.get(i).ok_or("lot coupé")?;
        i += 1;
        let (n, j) = lire_varint(corps, i)?;
        let cle = tranche(j, n)?;
        i = j + n as usize;
        let mut valeur = Vec::new();
        if genre == 1 {
            let (n, j) = lire_varint(corps, i)?;
            valeur = tranche(j, n)?;
            i = j + n as usize;
        } else if genre != 0 {
            return Err(format!("opération inconnue {genre}"));
        }
        operations.push((genre, cle, valeur));
    }
    Ok((sequence, nombre, operations))
}

/// (numéro du journal courant, dernière séquence) d'un MANIFEST.
pub fn manifeste(donnees: &[u8]) -> Result<(u64, u64), String> {
    let (mut journal, mut derniere) = (0, 0);
    for edition in enregistrements(donnees)? {
        let mut i = 0;
        while i < edition.len() {
            let (etiquette, j) = lire_varint(&edition, i)?;
            i = j;
            let sauter = |i: usize| -> Result<usize, String> {
                let (n, j) = lire_varint(&edition, i)?;
                Ok(j + n as usize)
            };
            match etiquette {
                1 => i = sauter(i)?, // comparateur
                2..=4 | 9 => {
                    let (valeur, j) = lire_varint(&edition, i)?;
                    i = j;
                    if etiquette == 2 {
                        journal = valeur;
                    } else if etiquette == 4 {
                        derniere = derniere.max(valeur);
                    }
                }
                5 => {
                    i = lire_varint(&edition, i)?.1;
                    i = sauter(i)?;
                }
                6 => {
                    i = lire_varint(&edition, i)?.1;
                    i = lire_varint(&edition, i)?.1;
                }
                7 => {
                    for _ in 0..3 {
                        i = lire_varint(&edition, i)?.1;
                    }
                    for _ in 0..2 {
                        i = sauter(i)?;
                    }
                }
                _ => return Err(format!("MANIFEST : étiquette inconnue {etiquette}")),
            }
        }
    }
    Ok((journal, derniere))
}

/// Le texte d'un journal LevelDB auquel on ajoute l'enregistrement `corps`,
/// découpé comme LevelDB le fait (log_writer.cc).
pub fn ajouter(journal: &[u8], corps: &[u8]) -> Vec<u8> {
    let mut sortie = journal.to_vec();
    let mut reste_a_ecrire = corps;
    let mut premier = true;
    loop {
        let mut reste = BLOC - sortie.len() % BLOC;
        if reste < ENTETE {
            sortie.extend(std::iter::repeat_n(0u8, reste));
            reste = BLOC;
        }
        let place = reste - ENTETE;
        let n = place.min(reste_a_ecrire.len());
        let (morceau, suite) = reste_a_ecrire.split_at(n);
        reste_a_ecrire = suite;
        let genre = match (premier, reste_a_ecrire.is_empty()) {
            (true, true) => PLEIN,
            (true, false) => PREMIER,
            (false, true) => DERNIER,
            (false, false) => MILIEU,
        };
        let mut c = vec![genre];
        c.extend_from_slice(morceau);
        sortie.extend_from_slice(&masquer(crc32c(&c)).to_le_bytes());
        sortie.extend_from_slice(&(morceau.len() as u16).to_le_bytes());
        sortie.push(genre);
        sortie.extend_from_slice(morceau);
        premier = false;
        if reste_a_ecrire.is_empty() {
            return sortie;
        }
    }
}

fn contient(foin: &[u8], aiguille: &[u8]) -> bool {
    !aiguille.is_empty() && foin.windows(aiguille.len()).any(|w| w == aiguille)
}

/// fichiers : nom → contenu de la base (CURRENT, MANIFEST-*, *.log, *.ldb).
/// Rend Some((nom du journal, nouveau contenu)), ou None si la clé y est déjà.
pub fn regler(fichiers: &BTreeMap<String, Vec<u8>>) -> Result<Option<(String, Vec<u8>)>, String> {
    let courant = fichiers.get("CURRENT").map(|c| String::from_utf8_lossy(c).trim().to_string()).unwrap_or_default();
    if !courant.starts_with("MANIFEST-") || !fichiers.contains_key(&courant) {
        return Err("pas de MANIFEST courant".into());
    }
    let (numero, mut derniere) = manifeste(&fichiers[&courant])?;
    // LevelDB rejoue tous les journaux numérotés à partir de celui du
    // MANIFEST (Chromium les réutilise sans le récrire) : le courant est le
    // plus récent.
    let mut journaux: Vec<(u64, &String)> = fichiers.keys().filter_map(|n| {
        let num = n.strip_suffix(".log")?;
        if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let v: u64 = num.parse().ok()?;
        (v >= numero).then_some((v, n))
    }).collect();
    journaux.sort();
    let Some(&(_, nom)) = journaux.last() else { return Err("aucun journal".into()) };
    let fin_de_cle = CLE.rsplit(|&o| o == 1).next().unwrap_or(CLE);
    for (autre, contenu) in fichiers {
        if autre.ends_with(".log") {
            for corps in enregistrements(contenu)? {
                let (sequence, nombre, operations) = contenu_lot(&corps)?;
                derniere = derniere.max((sequence + nombre as u64).saturating_sub(1));
                if operations.iter().any(|(_, c, _)| c == CLE) {
                    return Ok(None);
                }
            }
        } else if autre.ends_with(".ldb") && contient(contenu, fin_de_cle) {
            return Ok(None); // écrite puis compactée : déjà choisie
        }
    }
    Ok(Some((nom.clone(), ajouter(&fichiers[nom], &lot(derniere + 1, &[(CLE, VALEUR)])))))
}

/// Personne ne tient le verrou de la base (Chromium le prend en l'ouvrant).
pub fn base_libre(base: &Path) -> bool {
    let Ok(f) = std::fs::OpenOptions::new().read(true).append(true).create(true).open(base.join("LOCK")) else {
        return false;
    };
    // SAFETY: lockf sur un descripteur qui nous appartient.
    unsafe {
        if libc::lockf(f.as_raw_fd(), libc::F_TLOCK, 0) != 0 {
            return false;
        }
        libc::lockf(f.as_raw_fd(), libc::F_ULOCK, 0);
    }
    true
}

/// Active le mode de compatibilité des menus si c'est à faire. Rend « fait »
/// (noté avant), « écrit », « déjà » (la clé y était), ou None : rien de
/// fait, à réessayer (Steam jamais ouvert, ou ouvert).
pub fn passe(steam: &Path, etat: &Path, avant: &Path, tourne: &mut dyn FnMut() -> bool) -> Result<Option<&'static str>, String> {
    if etat.exists() {
        return Ok(Some("fait"));
    }
    let base = steam.join(BASE);
    if !base.join("CURRENT").is_file() {
        return Ok(None); // Steam jamais ouvert : la base n'existe pas encore
    }
    if tourne() || !base_libre(&base) {
        return Ok(None);
    }
    let mut fichiers = BTreeMap::new();
    for e in std::fs::read_dir(&base).map_err(|e| e.to_string())?.flatten() {
        let nom = e.file_name().to_string_lossy().into_owned();
        if nom == "CURRENT" || nom.starts_with("MANIFEST-") || nom.ends_with(".log") || nom.ends_with(".ldb") {
            fichiers.insert(nom, std::fs::read(e.path()).map_err(|e| e.to_string())?);
        }
    }
    let noter = |t: &str| crate::commun::ecrire(etat, &format!("{t}\n"), 0o644).map_err(|e| e.to_string());
    let Some((nom, nouveau)) = regler(&fichiers).map_err(|e| format!("localStorage : {e}"))? else {
        noter("la personne avait déjà choisi")?;
        return Ok(Some("déjà"));
    };
    std::fs::create_dir_all(avant).map_err(|e| e.to_string())?;
    std::fs::copy(base.join(&nom), avant.join(&nom)).map_err(|e| e.to_string())?;
    let ancien = fichiers[&nom].len();
    let mut f = std::fs::OpenOptions::new().append(true).open(base.join(&nom)).map_err(|e| e.to_string())?;
    f.write_all(&nouveau[ancien..]).map_err(|e| e.to_string())?;
    noter("mode de compatibilité des menus activé")?;
    super::dire("steam menus", "mode de compatibilité des menus activé");
    Ok(Some("écrit"))
}

#[cfg(test)]
mod essais {
    use super::*;
    use crate::steam::essais::dossier;

    const META: &[u8] = b"META:https://steamloopback.host";

    fn manifeste_neuf() -> Vec<u8> {
        // Un MANIFEST tel que LevelDB l'écrit à la création : comparateur,
        // journal 0, fichier suivant 2, séquence 0.
        let mut e = varint(1);
        e.extend(varint(26));
        e.extend_from_slice(b"leveldb.BytewiseComparator");
        for v in [2, 0, 3, 2, 4, 0] {
            e.extend(varint(v));
        }
        ajouter(b"", &e)
    }

    fn base(lots: &[(u64, Vec<(&[u8], &[u8])>)]) -> BTreeMap<String, Vec<u8>> {
        let mut contenu = Vec::new();
        for (s, ops) in lots {
            contenu = ajouter(&contenu, &lot(*s, ops));
        }
        BTreeMap::from([
            ("CURRENT".to_string(), b"MANIFEST-000001\n".to_vec()),
            ("MANIFEST-000001".to_string(), manifeste_neuf()),
            ("000003.log".to_string(), contenu),
        ])
    }

    fn dernier_lot(contenu: &[u8]) -> (u64, u32, Vec<Operation>) {
        contenu_lot(enregistrements(contenu).unwrap().last().unwrap()).unwrap()
    }

    fn petit() -> BTreeMap<String, Vec<u8>> {
        base(&[(1, vec![(b"VERSION", b"1")]), (2, vec![(META, b"\x08\x01")])])
    }

    #[test]
    fn crc32c_et_varint() {
        // Valeurs de référence (RFC 3720, et crc32c_test.cc de LevelDB).
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
        assert_eq!(crc32c(&[0; 32]), 0x8A91_36AA);
        assert_eq!(crc32c(&[0xff; 32]), 0x62A8_AB43);
        assert_eq!(masquer(0), 0xA282_EAD8);
        assert_eq!(lire_varint(&varint(300), 0), Ok((300, 2)));
        assert_eq!(varint(127), b"\x7f");
    }

    #[test]
    fn le_lot_ajoute() {
        let p = petit();
        let (nom, nouveau) = regler(&p).unwrap().unwrap();
        let (seq, nombre, ops) = dernier_lot(&nouveau);
        assert!(nom == "000003.log" && seq == 3 && nombre == 1);
        assert_eq!(ops, vec![(1, CLE.to_vec(), VALEUR.to_vec())]);
        assert!(nouveau.starts_with(&p["000003.log"]));
        assert_eq!(enregistrements(&nouveau).unwrap().len(), 3);
        let mut encore = p.clone();
        encore.insert("000003.log".into(), nouveau);
        assert_eq!(regler(&encore), Ok(None));
        for valeur in [b"\x01true".as_slice(), b"\x01false"] {
            let deja = base(&[(1, vec![(b"VERSION", b"1")]), (7, vec![(META, b"x"), (CLE, valeur)])]);
            assert_eq!(regler(&deja), Ok(None), "le choix de la personne, gardé");
        }
        let mut compacte = p.clone();
        compacte.insert("000005.ldb".into(), b"\x00\x10EnableContextMenuBlurDelay3\x05\x01true".to_vec());
        assert_eq!(regler(&compacte), Ok(None));
    }

    #[test]
    fn les_blocs_de_32_kio() {
        let v = vec![b'v'; 32737];
        let long = base(&[(1, vec![(b"k", &v)])]);
        assert_eq!(BLOC - long["000003.log"].len(), 6);
        let (_, plein) = regler(&long).unwrap().unwrap();
        let n = long["000003.log"].len();
        assert_eq!(&plein[n..BLOC], &[0; 6]);
        assert_eq!(enregistrements(&plein).unwrap().len(), 2);
        assert_eq!(dernier_lot(&plein).2[0].1, CLE);
        let g = vec![b'v'; 70000];
        let gros = base(&[(1, vec![(b"k", &g)])]);
        let d = &gros["000003.log"];
        assert_eq!(enregistrements(d).unwrap().len(), 1);
        let (mut types, mut i) = (Vec::new(), 0);
        while i < d.len() {
            if BLOC - i % BLOC < ENTETE {
                i += BLOC - i % BLOC;
                continue;
            }
            let longueur = u16::from_le_bytes([d[i + 4], d[i + 5]]) as usize;
            types.push(d[i + 6]);
            i += ENTETE + longueur;
        }
        assert_eq!(types, [PREMIER, MILIEU, DERNIER]);
    }

    #[test]
    fn deux_journaux_et_les_bases_illisibles() {
        let mut deux = base(&[(1, vec![(b"VERSION", b"1")])]);
        deux.insert("000004.log".into(), ajouter(b"", &lot(9, &[(META, b"y")])));
        let (nom, nouveau) = regler(&deux).unwrap().unwrap();
        assert!(nom == "000004.log" && dernier_lot(&nouveau).0 == 10);
        let p = petit();
        let j = &p["000003.log"];
        let mut abime = j[..j.len() - 1].to_vec();
        abime.push(0);
        let mut zeros = j.clone();
        zeros.extend([0; 20]);
        for contenu in [abime, j[..j.len() - 3].to_vec(), zeros] {
            let mut m = p.clone();
            m.insert("000003.log".into(), contenu);
            assert!(regler(&m).is_err());
        }
        let mut sans = p.clone();
        sans.remove("CURRENT");
        assert!(regler(&sans).is_err());
        let mut sans = p.clone();
        sans.remove("000003.log");
        assert!(regler(&sans).is_err());
    }

    #[test]
    fn une_passe_complete() {
        let d = dossier("menus");
        let (steam, etat, avant) = (d.join("Steam"), d.join("etat/steam-menus"), d.join("etat/avant"));
        let base_ = steam.join(BASE);
        assert_eq!(passe(&steam, &etat, &avant, &mut || false), Ok(None));
        assert!(!etat.exists());
        std::fs::create_dir_all(&base_).unwrap();
        let p = petit();
        for (n, c) in &p {
            std::fs::write(base_.join(n), c).unwrap();
        }
        std::fs::write(base_.join("LOCK"), b"").unwrap();
        let journal = base_.join("000003.log");
        assert_eq!(passe(&steam, &etat, &avant, &mut || true), Ok(None));
        assert_eq!(std::fs::read(&journal).unwrap(), p["000003.log"]);
        // Un autre processus tient le verrou (Chromium) : lockf est par processus.
        let verrou = std::fs::OpenOptions::new().read(true).append(true).open(base_.join("LOCK")).unwrap();
        // SAFETY: l'enfant ne fait que prendre le verrou, dormir et sortir.
        let pid = unsafe { libc::fork() };
        if pid == 0 {
            unsafe {
                libc::lockf(verrou.as_raw_fd(), libc::F_LOCK, 0);
                libc::sleep(2);
                libc::_exit(0);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(passe(&steam, &etat, &avant, &mut || false), Ok(None), "base verrouillée par un autre");
        assert_eq!(std::fs::read(&journal).unwrap(), p["000003.log"]);
        unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) };
        assert_eq!(passe(&steam, &etat, &avant, &mut || false), Ok(Some("écrit")));
        assert_eq!(dernier_lot(&std::fs::read(&journal).unwrap()).2[0].1, CLE);
        assert_eq!(std::fs::read(avant.join("000003.log")).unwrap(), p["000003.log"]);
        assert!(etat.exists());
        // La personne éteint le mode : on n'y revient pas.
        let eteint = ajouter(&std::fs::read(&journal).unwrap(), &lot(9, &[(CLE, b"\x01false")]));
        std::fs::write(&journal, &eteint).unwrap();
        let mut regarde = false;
        assert_eq!(passe(&steam, &etat, &avant, &mut || { regarde = true; false }), Ok(Some("fait")));
        assert!(!regarde && std::fs::read(&journal).unwrap() == eteint);
        std::fs::remove_file(&etat).unwrap();
        assert_eq!(passe(&steam, &etat, &avant, &mut || false), Ok(Some("déjà")));
        assert!(std::fs::read(&journal).unwrap() == eteint && etat.exists());
        std::fs::remove_file(&etat).unwrap();
        std::fs::write(&journal, [1, 2, 3]).unwrap();
        assert!(passe(&steam, &etat, &avant, &mut || false).is_err());
        assert!(std::fs::read(&journal).unwrap() == [1, 2, 3] && !etat.exists());
        let _ = std::fs::remove_dir_all(d);
    }
}
