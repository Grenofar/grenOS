//! Le moteur de l'installation de grenOS (22 novembre, en Rust le 9 décembre).
//!
//! Grenofar : « refais le système de partition, des fois ce n'est pas
//! cliquable ; il fallait attendre avant de pouvoir cliquer — avec supprimer
//! une partition, créer pour grenOS, et une taille en Gio qu'on change ».
//! Le 9 décembre : RÉDUIRE WINDOWS pour installer grenOS sur le même disque,
//! ce que Calamares savait faire (« sur un PC à un seul disque plein, c'est
//! le plus gros manque »).
//!
//! L'écran est le nôtre (grenos-ui, page « installation ») ; ce programme
//! fait le travail, en root, et ne fait QUE ce que le plan dit.
//!
//! ```text
//! grenos-installation lister              l'état des disques, en JSON
//! grenos-installation installer < plan    le plan (JSON) sur l'entrée standard
//! ```
//!
//! TOUT SE VÉRIFIE AVANT LA PREMIÈRE ÉCRITURE. Ce programme efface des disques :
//!   - un disque qui porte le système qui tourne (la clé, /, /run/live) n'est
//!     jamais proposé, et jamais accepté ;
//!   - chaque disque a une empreinte (modèle, série, taille, partitions). Elle
//!     est relue au moment d'agir : sda devenu sdb, une partition qui a bougé
//!     → arrêt, rien n'est touché ;
//!   - le plan (place, taille, partition EFI, réduction) est calculé en
//!     mémoire et refusé AVANT de supprimer quoi que ce soit (`calculer`,
//!     essayé sans disque par `cargo test`) ;
//!   - un disque formaté sans table des partitions n'est pas de l'espace libre :
//!     il ne se prend qu'avec « Effacer tout le disque » ;
//!   - la partition EFI d'un AUTRE disque (celle de Windows, celle d'une clé —
//!     la panne du 21 novembre) n'est jamais utilisée ;
//!   - Windows ne se réduit que si ntfsresize le permet ET garde de la marge :
//!     jamais un Windows en veille prolongée (démarrage rapide), à vérifier
//!     (chkdsk) ou chiffré par BitLocker. La réduction passe AVANT toute
//!     suppression : si elle échoue, rien d'autre n'a bougé.
//!
//! Lignes pour l'écran : « AVANCE <0-100> <phrase> », « ERREUR <phrase> »,
//! « FINI ». L'unité du plan est le Mio ; sfdisk, lui, reçoit des SECTEURS :
//! avec une unité, il réaligne sur la taille d'écriture que le disque annonce
//! (33 Mo chez certains boîtiers USB), et les bornes montrées ne tiendraient
//! plus. ntfsresize reçoit des OCTETS : son « M » vaut un million d'octets.
//!
//! Réservé aux essais : GRENOS_IMAGES, GRENOS_SANS_EFI, GRENOS_SANS_NVRAM.

pub mod reel;
#[cfg(test)]
mod essais;

use crate::commun::{entier, texte, vrai};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const MIO: u64 = 1024 * 1024;
pub const EFI_MIO: u64 = 512;
pub const EFI_MINIMUM_MIO: u64 = 90;
/// Un grenOS chiffré (1er janvier 2027) garde `/boot` en clair, à part : le
/// noyau et de quoi demander la phrase. Le demander plus tôt, dans GRUB, c'est
/// la demander sur un clavier QWERTY, quel que soit le clavier choisi : sur un
/// AZERTY, la bonne phrase serait refusée. 1 Gio : trois noyaux et leurs images.
pub const BOOT_MIO: u64 = 1024;
/// LA CLÉ DE SECOURS (1er janvier 2027) : une phrase oubliée voulait dire des
/// fichiers perdus. Tirée au sort, montrée une fois à la fin de l'installation,
/// elle ouvre le disque comme la phrase.
///
/// Dix-sept lettres, pas vingt-six : seulement celles qui sont AU MÊME ENDROIT
/// sur un clavier AZERTY, QWERTY et QWERTZ. Si le clavier du démarrage n'est pas
/// le bon, c'est justement le jour où l'on a besoin d'elle. Ni i, l, o, qu'on lit
/// de travers sur un papier. 24 lettres : 98 bits, personne ne la devinera.
pub const LETTRES_SECOURS: &[u8; 17] = b"bcdefghjknprstuvx";
pub const LONGUEUR_SECOURS: usize = 24;

pub fn cle_de_secours() -> Result<String, String> {
    let mut cle = String::with_capacity(LONGUEUR_SECOURS);
    // Au-delà, un octet donnerait plus de chances aux premières lettres.
    let limite = 256 - 256 % LETTRES_SECOURS.len();
    while cle.len() < LONGUEUR_SECOURS {
        let mut octets = [0u8; 32];
        getrandom::getrandom(&mut octets).map_err(|e| format!("pas de hasard : {e}"))?;
        for o in octets.iter().map(|o| *o as usize).filter(|o| *o < limite) {
            if cle.len() < LONGUEUR_SECOURS {
                cle.push(LETTRES_SECOURS[o % LETTRES_SECOURS.len()] as char);
            }
        }
    }
    Ok(cle)
}

pub fn secours_valide(cle: &str) -> bool {
    cle.len() == LONGUEUR_SECOURS && cle.bytes().all(|c| LETTRES_SECOURS.contains(&c))
}

/// Par quatre, comme on la montre : « bcde fghj … ».
pub fn secours_en_groupes(cle: &str) -> String {
    cle.as_bytes().chunks(4).map(|g| String::from_utf8_lossy(g).into_owned()).collect::<Vec<_>>().join(" ")
}

/// Le nom du volume une fois ouvert : /dev/mapper/grenos-racine.
pub const COFFRE: &str = "grenos-racine";
/// Ce qui demande la phrase au démarrage, en français.
pub const DEMANDE: &str = "/usr/lib/grenos/grenos-phrase";
pub const EFI_LIBRE_MIO: u64 = 16;
/// Calamares acceptait 15 Gio (welcome.conf, requiredStorage) : 14 pour la
/// racine et 512 Mio pour l'EFI y tiennent. À 20, une VM de 20 Gio était
/// refusée, pour un système qui pèse 4,2 Gio installé (mesuré en CI).
pub const MINIMUM_RACINE_MIO: u64 = 14 * 1024;
pub const TROU_MINIMUM_MIO: u64 = 1024;
pub const DISQUE_MINIMUM_MIO: u64 = 8 * 1024;
/// Ce que Windows garde AU-DELÀ de ce qu'il occupe : ses mises à jour, son
/// fichier d'échange et sa veille en ont besoin. Calamares laissait la même
/// chose à la main ; Windows lui-même refuse de descendre sous ce qu'il
/// occupe plus quelques Gio.
pub const MARGE_WINDOWS_MIO: u64 = 10 * 1024;
pub const MARQUE_REUSSIE: &str = "/run/grenos/installation-reussie";
pub const VERROU: &str = "/run/grenos/installation.verrou";
pub const JOURNAL: &str = "/var/log/grenos-installation.log";
pub const AIDES: &str = "/usr/share/calamares/helpers";

pub const TYPE_EFI: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
pub const TYPE_LINUX: &str = "0fc63daf-8483-4772-8e79-3d69d8477de4";
pub const TYPE_MSR: &str = "e3c9e316-0b5c-4db8-817d-f92df00215ae";
pub const TYPE_SECOURS_WINDOWS: &str = "de94bba4-06d1-4d40-a16a-bfd50179d6ac";
pub const TYPE_SWAP: &str = "0657fd6d-a4ab-43c4-84e5-0933c84b4f4f";
const CONTENEURS_MBR: [&str; 3] = ["5", "f", "85"];

/// Les mêmes noms refusés que l'assistant (premier.rs, RESERVES).
const RESERVES: [&str; 13] = [
    "root", "daemon", "bin", "sys", "sync", "nobody", "systemd", "lightdm",
    "messagebus", "grenos", "admin", "user", "live",
];

/// Une raison de s'arrêter, dite telle quelle à la personne.
#[derive(Debug, Clone, PartialEq)]
pub struct Arret(pub String);

impl std::fmt::Display for Arret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

pub fn arret<T>(texte: impl Into<String>) -> Result<T, Arret> {
    Err(Arret(texte.into()))
}

/// Ce qu'une commande a rendu.
#[derive(Debug, Clone, Default)]
pub struct Sortie {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Tout ce qui touche à la machine passe par ici : le vrai (`reel::Reel`)
/// lance les commandes, celui des essais les note sans rien faire.
pub trait Systeme {
    /// Lance une commande ; une erreur arrête l'installation, avec sa phrase.
    /// `entree` ne va JAMAIS au journal : le mot de passe y passe.
    fn courir(&mut self, commande: &[&str], entree: Option<&str>, tolerer: bool) -> Result<Sortie, Arret>;
    fn blocs(&mut self) -> Result<Vec<Value>, Arret>;
    fn lire_table(&mut self, chemin: &str) -> Option<Value>;
    /// Ce que ntfsresize dit du minimum de ce NTFS, en octets, ou pourquoi
    /// il refuse (veille prolongée, chkdsk…), en une phrase pour la personne.
    fn ntfs_minimum(&mut self, partition: &str) -> Result<u64, String>;
    fn images(&mut self) -> Result<Vec<String>, Arret>;
    fn place_dans_efi(&mut self, partition: &str) -> Result<(), Arret>;
    fn montages_a_part(&mut self) -> Result<(), Arret>;
    fn aide(&mut self, cible: &Path, nom: &str) -> Result<String, Arret>;
    fn en_essai(&self) -> bool;
    fn en_direct(&self) -> bool;
    fn en_uefi(&self) -> bool;
    fn est_root(&self) -> bool;
    fn un_seul(&mut self) -> Result<(), Arret>;
    fn noter(&mut self, texte: &str);
    fn annoncer(&mut self, ligne: &str);
    fn partition_au_debut(&mut self, disque: &str, debut_mio: u64) -> Result<String, Arret>;
    fn noms_systeme(&self) -> HashSet<String>;
    fn fuseau_existe(&self, fuseau: &str) -> bool;
    fn lier(&mut self, vers: &str, chemin: &Path) -> Result<(), Arret>;
    fn copier(&mut self, cible: &Path, images: &[String]) -> Result<(), Arret>;
    fn dossier_temporaire(&mut self, prefixe: &str) -> Result<PathBuf, Arret>;
    /// Les Wi-Fi enregistrés pendant la session de la clé : (nom, contenu).
    fn reseaux(&self) -> Vec<(String, String)>;
}

pub fn avance(s: &mut dyn Systeme, part: f64, phrase: &str) {
    let part = part as u32;
    s.annoncer(&format!("AVANCE {part} {phrase}"));
    s.noter(&format!("{part} % {phrase}"));
}

// -------------------------------------------------- l'état des disques (pur)

const MONTAGES_DU_SYSTEME: [&str; 6] = ["/", "/usr", "/var", "/home", "/boot", "/boot/efi"];
const MONTAGES_DE_LA_CLE: [&str; 3] = ["/run/live/", "/usr/lib/live/mount/", "/lib/live/mount/"];

fn points(bloc: &Value) -> Vec<String> {
    bloc.get("mountpoints").and_then(Value::as_array)
        .map(|l| l.iter().filter_map(Value::as_str).filter(|m| !m.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

fn enfants(bloc: &Value) -> &[Value] {
    bloc.get("children").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// Ce disque porte-t-il le système qui tourne, ou la clé ?
pub fn porte_le_systeme(bloc: &Value) -> bool {
    points(bloc).iter().any(|m| MONTAGES_DU_SYSTEME.contains(&m.as_str()) || MONTAGES_DE_LA_CLE.iter().any(|d| m.starts_with(d)))
        || enfants(bloc).iter().any(porte_le_systeme)
}

/// Un volume chiffré, LVM ou RAID ouvert dessus.
fn volume_ouvert(bloc: &Value) -> bool {
    enfants(bloc).iter().any(|e| texte(e.get("type")) != "part" || !enfants(e).is_empty())
}

/// Le genre d'une partition (pour sa couleur) et son nom pour la personne.
pub fn genre(type_partition: &str, info: &Value) -> (&'static str, String) {
    let fs = texte(info.get("fstype")).to_lowercase();
    let etiquette = texte(info.get("label")).trim().to_string();
    let suite = if etiquette.is_empty() { String::new() } else { format!(" — {etiquette}") };
    match () {
        _ if type_partition == TYPE_EFI || type_partition == "ef" => ("efi", "Démarrage (EFI)".into()),
        _ if type_partition == TYPE_MSR => ("microsoft", "Réservée à Windows".into()),
        _ if type_partition == TYPE_SECOURS_WINDOWS => ("microsoft", "Récupération de Windows".into()),
        _ if fs == "bitlocker" => ("windows", "Windows chiffré (BitLocker)".into()),
        _ if fs == "ntfs" => ("windows", format!("Windows ou fichiers (NTFS){suite}")),
        _ if fs == "ext4" && etiquette.to_lowercase() == "grenos" => ("grenos", "grenOS".into()),
        _ if fs == "swap" || type_partition == TYPE_SWAP => ("swap", "Mémoire d'échange".into()),
        _ if fs == "crypto_luks" => ("linux", "Linux chiffré".into()),
        _ if ["ext4", "ext3", "ext2", "btrfs", "xfs", "f2fs"].contains(&fs.as_str()) => ("linux", format!("Linux ({fs}){suite}")),
        _ if fs == "vfat" || fs == "exfat" => ("donnees", format!("Fichiers ({fs}){suite}")),
        _ => ("autre", format!("Partition{suite}")),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Trou {
    pub debut_mio: u64,
    pub taille_mio: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Partition {
    pub dev: String,
    pub debut_mio: u64,
    pub fin_mio: u64,
    pub taille_mio: u64,
    pub fs: String,
    pub genre: String,
    pub nom: String,
    pub efi_utilisable: bool,
    /// Windows (NTFS) qui peut se réduire : la plus petite taille qu'il peut
    /// garder, marge comprise. Absent sinon.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reductible_mio: Option<u64>,
    /// Pourquoi ce Windows ne peut pas se réduire, dit à la personne.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reduction_raison: Option<String>,
    #[serde(skip)]
    pub exact: (u64, u64, String),
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Disque {
    pub dev: String,
    pub modele: String,
    pub sorte: String,
    pub taille_mio: u64,
    pub etat: String,
    pub raison: String,
    pub premier_mio: u64,
    pub fin_mio: u64,
    pub partitions: Vec<Partition>,
    pub libres: Vec<Trou>,
    pub empreinte: String,
}

/// Les espaces libres d'au moins 1 Gio, en Mio. Le même calcul est fait par
/// la page (installation.js) quand elle montre une suppression.
pub fn trous(premier: u64, fin: u64, partitions: &[Partition]) -> Vec<Trou> {
    let mut triees: Vec<&Partition> = partitions.iter().collect();
    triees.sort_by_key(|p| p.debut_mio);
    let mut libres = Vec::new();
    let mut position = premier;
    for p in triees {
        if p.debut_mio >= position + TROU_MINIMUM_MIO {
            libres.push(Trou { debut_mio: position, taille_mio: p.debut_mio - position });
        }
        position = position.max(p.fin_mio);
    }
    if fin >= position + TROU_MINIMUM_MIO {
        libres.push(Trou { debut_mio: position, taille_mio: fin - position });
    }
    libres
}

fn plafond(a: u64, b: u64) -> u64 {
    a.div_ceil(b)
}

/// Un disque de lsblk et sa table (sfdisk -J) → ce que l'écran montre.
pub fn decrire(bloc: &Value, table: Option<&Value>) -> Disque {
    let taille = entier(bloc.get("size")) / MIO;
    let pttype = texte(bloc.get("pttype")).to_lowercase();
    let enfants_par_chemin = |chemin: &str| enfants(bloc).iter().find(|e| texte(e.get("path")) == chemin).cloned().unwrap_or(json!({}));
    let (mut premier, mut fin) = (1, taille.saturating_sub(1));
    let mut partitions = Vec::new();
    if let Some(table) = table {
        let secteur = match entier(table.get("sectorsize")) { 0 => 512, s => s };
        if texte(table.get("label")) == "gpt" && table.get("firstlba").is_some() && table.get("lastlba").is_some() {
            premier = plafond(entier(table.get("firstlba")) * secteur, MIO).max(1);
            fin = ((entier(table.get("lastlba")) + 1) * secteur / MIO).min(taille.saturating_sub(1));
        }
        for p in table.get("partitions").and_then(Value::as_array).into_iter().flatten() {
            let sorte = match p.get("type") {
                Some(Value::String(s)) => s.to_lowercase(),
                Some(v) => v.to_string().to_lowercase(),
                None => String::new(),
            };
            if CONTENEURS_MBR.contains(&sorte.as_str()) {
                continue;
            }
            let debut = entier(p.get("start")) * secteur;
            let bout = debut + entier(p.get("size")) * secteur;
            let node = texte(p.get("node"));
            let info = enfants_par_chemin(&node);
            let (g, nom) = genre(&sorte, &info);
            let fs = texte(info.get("fstype"));
            partitions.push(Partition {
                efi_utilisable: g == "efi" && fs == "vfat" && (bout - debut) / MIO >= EFI_MINIMUM_MIO,
                dev: node,
                debut_mio: debut / MIO,
                fin_mio: plafond(bout, MIO),
                taille_mio: (bout - debut) / MIO,
                fs,
                genre: g.into(),
                nom,
                reductible_mio: None,
                reduction_raison: None,
                exact: (debut, bout, sorte),
            });
        }
        partitions.sort_by_key(|p| p.debut_mio);
    }

    let a_des_enfants = !enfants(bloc).is_empty();
    let (etat, raison) = if volume_ouvert(bloc) {
        ("occupe", "Ce disque porte un volume chiffré, LVM ou RAID ouvert.")
    } else if !pttype.is_empty() && table.is_none() {
        ("effacer", "La table des partitions de ce disque est illisible.")
    } else if pttype.is_empty() && (!texte(bloc.get("fstype")).is_empty() || a_des_enfants) {
        ("effacer", "Ce disque contient des données, sans partitions : il ne se prend qu'en entier.")
    } else if pttype == "gpt" {
        ("gpt", "")
    } else if partitions.is_empty() && !a_des_enfants {
        ("vide", "")
    } else {
        ("effacer", "Ce disque est dans un ancien format (MBR) : il ne se prend qu'en entier.")
    };

    let transport = texte(bloc.get("tran")).to_lowercase();
    let sorte_disque = match transport.as_str() {
        "usb" => "Disque USB",
        "nvme" => "SSD NVMe",
        _ if vrai(bloc.get("rota")) => "Disque dur",
        _ => "SSD",
    };
    let chemin = texte(bloc.get("path"));
    let modele = match texte(bloc.get("model")).trim() {
        "" => chemin.clone(),
        m => m.to_string(),
    };
    let signature = json!([
        chemin, modele, bloc.get("serial"), bloc.get("size"), pttype, bloc.get("fstype"),
        partitions.iter().map(|p| json!([p.dev, p.fs, [p.exact.0, p.exact.1, p.exact.2]])).collect::<Vec<_>>(),
    ]);
    let empreinte = Sha256::digest(signature.to_string().as_bytes()).iter().map(|o| format!("{o:02x}")).collect();
    let libres = if etat == "gpt" || etat == "vide" { trous(premier, fin, &partitions) } else { Vec::new() };
    Disque {
        dev: chemin, modele, sorte: sorte_disque.into(), taille_mio: taille, etat: etat.into(), raison: raison.into(),
        premier_mio: premier, fin_mio: fin, partitions, libres, empreinte,
    }
}

/// Pourquoi ntfsresize refuse, dit pour quelqu'un qui n'a jamais ouvert un
/// terminal. Les phrases de ntfs-3g relevées dans ses sources (2022.10.3).
pub fn raison_ntfs(sortie: &str) -> String {
    let s = sortie.to_lowercase();
    if s.contains("hibernat") || s.contains("unsafe state") || s.contains("fast restart") {
        "Windows n'est pas vraiment éteint (démarrage rapide ou veille prolongée) : dans Windows, \
         maintiens Maj en cliquant « Arrêter », puis reviens ici."
            .into()
    } else if s.contains("chkdsk") || s.contains("inconsistent") || s.contains("dirty") {
        "Windows doit d'abord vérifier ce disque : démarre Windows une fois, puis reviens ici.".into()
    } else if s.contains("bitlocker") || s.contains("encrypted") {
        "Ce Windows est chiffré (BitLocker) : réduis-le depuis Windows, dans « Gestion des disques ».".into()
    } else {
        "Ce Windows ne peut pas être réduit d'ici : réduis-le depuis Windows, dans « Gestion des disques ».".into()
    }
}

/// « You might resize at 16666624 bytes or 17 MB » → 16666624.
pub fn minimum_ntfs(sortie: &str) -> Option<u64> {
    let apres = sortie.split("You might resize at ").nth(1)?;
    apres.split_whitespace().next()?.parse().ok()
}

/// La plus petite taille que Windows peut garder : ce qu'il occupe, arrondi
/// au Mio, plus sa marge.
pub fn garde_minimum(octets: u64) -> u64 {
    plafond(octets, MIO) + MARGE_WINDOWS_MIO
}

/// Les Windows (NTFS) d'un disque GPT : peuvent-ils se réduire, et jusqu'où ?
/// ntfsresize lit le volume (quelques secondes), il n'écrit rien.
pub fn reductions(s: &mut dyn Systeme, bloc: &Value, d: &mut Disque) {
    if d.etat != "gpt" {
        return;
    }
    let montes: HashSet<String> = enfants(bloc).iter().filter(|e| !points(e).is_empty()).map(|e| texte(e.get("path"))).collect();
    for p in d.partitions.iter_mut().filter(|p| p.genre == "windows") {
        let raison = if p.fs != "ntfs" {
            Some(raison_ntfs("bitlocker"))
        } else if p.exact.0 % MIO != 0 {
            Some("Ce Windows commence entre deux Mio (très ancien partitionnement) : il ne se réduit pas d'ici.".into())
        } else if montes.contains(&p.dev) {
            Some("Ce Windows est ouvert dans Fichiers : ferme-le (Éjecter), puis clique « Actualiser ».".into())
        } else {
            match s.ntfs_minimum(&p.dev) {
                Ok(octets) => {
                    let garde = garde_minimum(octets);
                    if garde + MINIMUM_RACINE_MIO <= p.taille_mio {
                        p.reductible_mio = Some(garde);
                        None
                    } else {
                        Some(format!(
                            "Ce Windows est trop plein pour faire de la place : il faut {} Gio libres dedans.",
                            (MINIMUM_RACINE_MIO + MARGE_WINDOWS_MIO).div_ceil(1024)
                        ))
                    }
                }
                Err(r) => Some(r),
            }
        };
        p.reduction_raison = raison;
    }
}

/// Une réduction de Windows, vérifiée : la partition, son numéro, sa
/// nouvelle taille.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Reduction {
    pub dev: String,
    pub numero: u32,
    pub taille_mio: u64,
}

/// Ce qui sera fait, vérifié en entier.
#[derive(Debug, Clone, Serialize)]
pub struct Operation {
    pub disque: String,
    pub table_neuve: bool,
    pub effacer: bool,
    pub partent: Vec<String>,
    pub reduire: Option<Reduction>,
    pub efi: Option<String>,
    pub efi_debut_mio: Option<u64>,
    /// Chiffré : `/boot`, juste avant la racine.
    pub boot_debut_mio: Option<u64>,
    pub racine_debut_mio: u64,
    pub racine_mio: u64,
}

/// Le numéro d'une partition : /dev/sda3 → 3, /dev/nvme0n1p12 → 12.
pub fn numero(dev: &str) -> Option<u32> {
    let chiffres: String = dev.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
    chiffres.parse().ok()
}

/// Un entier positif du plan : ni texte, ni booléen, ni nombre à virgule.
fn entier_du_plan(v: Option<&Value>) -> Option<u64> {
    match v {
        None | Some(Value::Null) => Some(0),
        Some(Value::Number(n)) => n.as_u64(),
        _ => None,
    }
}

/// Le plan, vérifié en entier, SANS RIEN ÉCRIRE.
pub fn calculer(disque: &Disque, plan: &Value) -> Result<Operation, Arret> {
    if plan.get("empreinte").and_then(Value::as_str) != Some(disque.empreinte.as_str()) {
        return arret("ce disque a changé depuis l'écran : rien n'a été touché, actualise la liste");
    }
    if disque.etat == "occupe" {
        return arret(disque.raison.clone());
    }
    let effacer = match plan.get("effacer") {
        None => false,
        Some(Value::Bool(b)) => *b,
        _ => return arret("plan illisible : rien n'a été touché"),
    };
    let supprimer: Vec<String> = match plan.get("supprimer") {
        None => Vec::new(),
        Some(Value::Array(l)) => {
            let mut v = Vec::new();
            for e in l {
                match e.as_str() {
                    Some(s) => v.push(s.to_string()),
                    None => return arret("une partition à supprimer n'existe pas : rien n'a été touché"),
                }
            }
            v
        }
        _ => return arret("plan illisible : rien n'a été touché"),
    };
    let Some(voulue) = entier_du_plan(plan.get("taille_mio")) else {
        return arret("taille illisible : rien n'a été touché");
    };
    let reduire = match plan.get("reduire") {
        None | Some(Value::Null) => None,
        Some(Value::Object(r)) => {
            let dev = r.get("dev").and_then(Value::as_str);
            let taille = match r.get("taille_mio") {
                Some(Value::Number(n)) => n.as_u64(),
                _ => None,
            };
            match (dev, taille) {
                (Some(d), Some(t)) => Some((d.to_string(), t)),
                _ => return arret("réduction illisible : rien n'a été touché"),
            }
        }
        _ => return arret("réduction illisible : rien n'a été touché"),
    };

    // Seulement OUI ou NON ici ; la phrase se vérifie avec le compte, et
    // n'entre jamais dans l'opération, que le journal recopie.
    let chiffre = match plan.get("chiffrement") {
        None | Some(Value::Null) => false,
        Some(Value::Object(_)) => true,
        _ => return arret("chiffrement illisible : rien n'a été touché"),
    };

    let connues: Vec<&str> = disque.partitions.iter().map(|p| p.dev.as_str()).collect();
    let (partent, debut, fin, efi, reduction) = if effacer {
        if !supprimer.is_empty() || reduire.is_some() {
            return arret("plan contradictoire : rien n'a été touché");
        }
        (connues.iter().map(|s| s.to_string()).collect::<Vec<_>>(), 1, disque.taille_mio - 1, None, None)
    } else {
        if disque.etat != "gpt" && disque.etat != "vide" {
            return arret(disque.raison.clone());
        }
        let uniques: HashSet<&String> = supprimer.iter().collect();
        if supprimer.iter().any(|d| !connues.contains(&d.as_str())) || uniques.len() != supprimer.len() {
            return arret("une partition à supprimer n'existe pas : rien n'a été touché");
        }
        let mut restent: Vec<Partition> = disque.partitions.iter().filter(|p| !supprimer.contains(&p.dev)).cloned().collect();
        let mut reduction = None;
        if let Some((dev, taille)) = reduire {
            let Some(p) = restent.iter_mut().find(|p| p.dev == dev) else {
                return arret("la partition à réduire n'est pas sur ce disque, ou elle part : rien n'a été touché");
            };
            let Some(garde) = p.reductible_mio else {
                return arret(p.reduction_raison.clone().unwrap_or_else(|| "cette partition ne se réduit pas : rien n'a été touché".into()));
            };
            if taille < garde || taille >= p.taille_mio {
                return arret("Windows ne peut pas prendre cette taille : rien n'a été touché");
            }
            let Some(n) = numero(&dev) else {
                return arret("la partition à réduire est illisible : rien n'a été touché");
            };
            p.fin_mio = p.debut_mio + taille;
            p.taille_mio = taille;
            reduction = Some(Reduction { dev, numero: n, taille_mio: taille });
        }
        let zone_voulue = plan.get("zone_mio").and_then(Value::as_u64);
        let Some(zone) = trous(disque.premier_mio, disque.fin_mio, &restent).into_iter().find(|t| Some(t.debut_mio) == zone_voulue) else {
            return arret("l'espace libre choisi n'existe pas : rien n'a été touché");
        };
        let efi = restent.iter().find(|p| p.efi_utilisable).map(|p| p.dev.clone());
        (supprimer, zone.debut_mio, zone.debut_mio + zone.taille_mio, efi, reduction)
    };

    let mut debut = debut;
    let mut efi_debut = None;
    if efi.is_none() {
        efi_debut = Some(debut);
        debut += EFI_MIO;
    }
    let maximum = fin.saturating_sub(debut);
    let taille = if voulue == 0 { maximum } else { voulue };
    let minimum = MINIMUM_RACINE_MIO + if chiffre { BOOT_MIO } else { 0 };
    if taille < minimum {
        return arret(format!("il faut au moins {} Gio pour grenOS{} : rien n'a été touché", minimum / 1024, if chiffre { " chiffré" } else { "" }));
    }
    if taille > maximum {
        return arret("la taille demandée ne tient pas dans cet espace : rien n'a été touché");
    }
    // La taille choisie est celle que prend grenOS EN TOUT, `/boot` compris.
    let (boot_debut, debut, taille) = if chiffre { (Some(debut), debut + BOOT_MIO, taille - BOOT_MIO) } else { (None, debut, taille) };
    Ok(Operation {
        disque: disque.dev.clone(),
        table_neuve: effacer || disque.etat == "vide",
        effacer,
        partent,
        reduire: reduction,
        efi,
        efi_debut_mio: efi_debut,
        boot_debut_mio: boot_debut,
        racine_debut_mio: debut,
        racine_mio: taille,
    })
}

/// Ce qui a été choisi pour le compte, le clavier et l'heure.
#[derive(Clone)]
pub struct Choisi {
    pub login: String,
    pub nom: String,
    pub mot_de_passe: String,
    /// La session s'ouvre-t-elle sans le demander ?
    pub ouverture_auto: bool,
    /// La phrase du disque chiffré. Elle ne sort d'ici que par une entrée
    /// standard : ni argument, ni journal, ni fichier.
    pub phrase: Option<String>,
    /// La clé de secours, avec la même règle.
    pub secours: Option<String>,
    pub disposition: String,
    pub variante: String,
    pub fuseau: String,
}

fn est_login(s: &str) -> bool {
    let mut c = s.chars();
    matches!(c.next(), Some('a'..='z')) && s.chars().count() <= 31 && c.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn est_fuseau(s: &str) -> bool {
    let morceaux: Vec<&str> = s.split('/').collect();
    (1..=3).contains(&morceaux.len())
        && morceaux.iter().all(|m| !m.is_empty() && m.chars().all(|c| c.is_ascii_alphanumeric() || "_+-".contains(c)))
}

/// Compte, clavier, fuseau : vérifiés eux aussi AVANT toute écriture.
pub fn verifier_reglages(plan: &Value, noms_pris: &HashSet<String>, fuseau_connu: &dyn Fn(&str) -> bool) -> Result<Choisi, Arret> {
    let champ = |groupe: &str, nom: &str| plan.get(groupe).and_then(|g| g.get(nom)).and_then(Value::as_str).map(String::from);
    let login = champ("compte", "login").unwrap_or_default();
    if !est_login(&login) || RESERVES.contains(&login.as_str()) || noms_pris.contains(&login) {
        return arret("ce nom de compte ne peut pas servir : choisis-en un autre, rien n'a été touché");
    }
    let nom = match champ("compte", "nom").unwrap_or_default().trim() {
        "" => login.clone(),
        n => n.to_string(),
    };
    // La même règle que la page (Rust, `is_control`).
    if nom.chars().count() > 60 || nom.chars().any(|c| c == ':' || c == ',' || c.is_control()) {
        return arret("ce nom contient un signe refusé (« : » ou « , ») : rien n'a été touché");
    }
    let mot = match plan.get("compte").and_then(|c| c.get("mot_de_passe")) {
        // OBLIGATOIRE (1er janvier 2027) : sans lui, tout programme de la
        // session devenait administrateur de la machine installée.
        None | Some(Value::Null) => return arret("il faut un mot de passe pour créer le compte : rien n'a été touché"),
        Some(Value::String(m)) if (1..=256).contains(&m.chars().count()) && !m.contains(['\n', '\r', '\0']) => m.clone(),
        _ => return arret("ce mot de passe ne peut pas servir : rien n'a été touché"),
    };
    let phrase = match plan.get("chiffrement") {
        None | Some(Value::Null) => None,
        Some(c) => match c.get("phrase") {
            // Huit signes : contrairement au compte, qui vole le disque a tout
            // son temps, et des milliards d'essais, pour la deviner.
            Some(Value::String(p)) if (8..=256).contains(&p.chars().count()) && !p.chars().any(char::is_control) => Some(p.clone()),
            _ => return arret("la phrase du disque doit faire au moins huit signes : rien n'a été touché"),
        },
    };
    let secours = match plan.get("chiffrement").and_then(|c| c.get("secours")) {
        None | Some(Value::Null) => None,
        Some(Value::String(c)) if secours_valide(c) => Some(c.clone()),
        _ => return arret("la clé de secours est illisible : rien n'a été touché"),
    };
    let disposition = champ("clavier", "disposition").unwrap_or_default();
    let variante = champ("clavier", "variante").unwrap_or_default();
    let disposition_valide = (2..=8).contains(&disposition.len()) && disposition.chars().all(|c| c.is_ascii_lowercase());
    let variante_valide = variante.len() <= 20 && variante.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if !disposition_valide || !variante_valide {
        return arret("clavier inconnu : rien n'a été touché");
    }
    let fuseau = plan.get("fuseau").and_then(Value::as_str).unwrap_or_default().to_string();
    if !est_fuseau(&fuseau) || !fuseau_connu(&fuseau) {
        return arret("fuseau horaire inconnu : rien n'a été touché");
    }
    let ouverture_auto = plan.get("compte").and_then(|c| c.get("ouverture_auto")).and_then(Value::as_bool).unwrap_or(false);
    Ok(Choisi { login, nom, mot_de_passe: mot, ouverture_auto, phrase, secours, disposition, variante, fuseau })
}

// ------------------------------------------------- l'état des disques (réel)

pub fn disques(s: &mut dyn Systeme) -> Result<Vec<(Value, Disque)>, Arret> {
    let sortes: &[&str] = if s.en_essai() { &["disk", "loop"] } else { &["disk"] };
    let mut liste = Vec::new();
    for b in s.blocs()? {
        let chemin = texte(b.get("path"));
        if !sortes.contains(&texte(b.get("type")).as_str()) || vrai(b.get("ro")) {
            continue;
        }
        if ["/dev/zram", "/dev/sr", "/dev/fd", "/dev/ram"].iter().any(|p| chemin.starts_with(p)) {
            continue;
        }
        if entier(b.get("size")) / MIO < DISQUE_MINIMUM_MIO || porte_le_systeme(&b) {
            continue;
        }
        let table = if texte(b.get("pttype")).is_empty() { None } else { s.lire_table(&chemin) };
        let mut d = decrire(&b, table.as_ref());
        reductions(s, &b, &mut d);
        liste.push((b, d));
    }
    Ok(liste)
}

/// Le calcul seul, pour l'essai qui compare l'écran et le moteur
/// (linux/tools/essai-installation-ecran.py) : `{"cas": [{"disque", "plan"}]}`
/// → pour chaque cas, l'opération ou `{"erreur": …}`. Ne lit aucun disque,
/// n'écrit rien : il ne demande pas root.
pub fn calculer_tous(entree: &Value) -> Value {
    let cas = entree.get("cas").and_then(Value::as_array).cloned().unwrap_or_default();
    Value::Array(cas.iter().map(|c| {
        let disque: Disque = match serde_json::from_value(c.get("disque").cloned().unwrap_or(Value::Null)) {
            Ok(d) => d,
            Err(e) => return json!({"erreur": format!("disque illisible : {e}")}),
        };
        match calculer(&disque, c.get("plan").unwrap_or(&Value::Null)) {
            Ok(op) => serde_json::to_value(op).unwrap_or(Value::Null),
            Err(e) => json!({"erreur": e.0}),
        }
    }).collect())
}

pub fn lister(s: &mut dyn Systeme) -> Result<Value, Arret> {
    let disques: Vec<Disque> = if s.en_direct() { disques(s)?.into_iter().map(|(_, d)| d).collect() } else { Vec::new() };
    Ok(json!({
        "efi": s.en_uefi(),
        "cle": s.en_direct(),
        "minimum_mio": MINIMUM_RACINE_MIO,
        "efi_mio": EFI_MIO,
        "boot_mio": BOOT_MIO,
        "trou_minimum_mio": TROU_MINIMUM_MIO,
        "disques": disques,
    }))
}

// ------------------------------------------------------------ les partitions

fn montages(bloc: &Value) -> Vec<(String, String)> {
    let mut trouves: Vec<(String, String)> = points(bloc).into_iter().map(|m| (texte(bloc.get("path")), m)).collect();
    for e in enfants(bloc) {
        trouves.extend(montages(e));
    }
    trouves
}

/// Referme le disque. Encore ouvert après : arrêt, jamais de démontage forcé.
pub fn fermer(s: &mut dyn Systeme, disque: &str) -> Result<(), Arret> {
    fn lu(s: &mut dyn Systeme, disque: &str) -> Result<Vec<(String, String)>, Arret> {
        let blocs = s.blocs()?;
        let Some(bloc) = blocs.iter().find(|b| texte(b.get("path")) == disque) else {
            return arret("le disque n'est plus branché");
        };
        if porte_le_systeme(bloc) {
            return arret("ce disque porte le système qui tourne : il n'est pas touché");
        }
        Ok(montages(bloc))
    }
    let mut ouverts = lu(s, disque)?;
    ouverts.sort_by_key(|(_, ou)| std::cmp::Reverse(ou.len()));
    for (chemin, ou) in ouverts {
        if ou == "[SWAP]" {
            s.courir(&["swapoff", &chemin], None, true)?;
        } else {
            s.courir(&["umount", &ou], None, true)?;
        }
    }
    s.courir(&["udevadm", "settle", "-t", "10"], None, true)?;
    if let Some((_, ou)) = lu(s, disque)?.first() {
        return arret(format!("{ou} est encore utilisé : ferme ce qui l'a ouvert, puis recommence"));
    }
    Ok(())
}

/// Windows réduit : d'abord son système de fichiers (un essai à blanc, puis
/// le vrai), ensuite sa partition, au même début. Dans cet ordre, un arrêt
/// au milieu laisse un NTFS plus petit que sa partition : Windows démarre.
fn reduire_windows(s: &mut dyn Systeme, disque: &str, secteur: u64, r: &Reduction) -> Result<(), Arret> {
    avance(s, 2.0, "Réduction de Windows (vérification)");
    let octets = (r.taille_mio * MIO).to_string();
    s.courir(&["ntfsresize", "--no-action", "--no-progress-bar", "--size", &octets, &r.dev], None, false)
        .map_err(|_| Arret("Windows ne peut pas être réduit à cette taille : rien n'a été touché".into()))?;
    avance(s, 3.0, "Réduction de Windows (peut prendre quelques minutes)");
    // ntfsresize demande « Are you sure you want to proceed (y/[n])? » ; pas
    // de --force, qui laisserait passer un volume que Windows doit vérifier.
    s.courir(&["ntfsresize", "--no-progress-bar", "--size", &octets, &r.dev], Some("y\n"), false)?;
    s.courir(&["udevadm", "settle", "-t", "15"], None, true)?;
    let n = r.numero.to_string();
    // « ,taille » : le début et le type restent ceux de la partition.
    s.courir(&["sfdisk", "--no-reread", "-N", &n, disque], Some(&format!(",{}\n", r.taille_mio * MIO / secteur)), false)?;
    s.courir(&["partx", "-u", disque], None, true)?;
    s.courir(&["udevadm", "settle", "-t", "15"], None, true)?;
    Ok(())
}

/// Ce que `partitionner` a créé.
#[derive(Debug, Clone, PartialEq)]
pub struct Creees {
    pub efi: String,
    pub boot: Option<String>,
    /// Ce qui se monte sur `/` : la partition, ou le coffre ouvert.
    pub racine: String,
    /// La partition chiffrée, sous le coffre.
    pub coffre: Option<String>,
}

/// Chiffrer, puis ouvrir. La phrase passe par l'entrée standard, SANS fin de
/// ligne : `--key-file -` la prendrait pour un signe de plus, et la phrase tapée
/// au démarrage serait refusée.
fn chiffrer(s: &mut dyn Systeme, partition: &str, phrase: &str, secours: Option<&str>) -> Result<String, Arret> {
    avance(s, 5.0, "Chiffrement du disque");
    s.courir(&["cryptsetup", "luksFormat", "--type", "luks2", "--batch-mode", "--label", "grenOS", "--key-file", "-", partition], Some(phrase), false)?;
    if let Some(cle) = secours {
        // Deux fois la même : d'un bloc, et par groupes de quatre comme elle est
        // écrite. Qui la recopie ne doit pas avoir à deviner s'il faut les espaces.
        //
        // pbkdf2, et peu de tours : ralentir les essais protège une phrase qu'on
        // devine, pas 98 bits de hasard. Et chaque clé lente de plus ferait
        // attendre au démarrage, à chaque phrase mal tapée.
        for forme in [cle.to_string(), secours_en_groupes(cle)] {
            s.courir(&["cryptsetup", "luksAddKey", "--batch-mode", "--pbkdf", "pbkdf2", "--pbkdf-force-iterations", "1000", partition],
                     Some(&format!("{phrase}\n{forme}\n")), false)?;
            // Essayée tout de suite : une clé de secours qui n'ouvre rien ne se
            // découvre que le jour où l'on n'a plus qu'elle.
            s.courir(&["cryptsetup", "open", "--test-passphrase", "--key-file", "-", partition], Some(&forme), false)?;
        }
    }
    s.courir(&["cryptsetup", "open", "--type", "luks2", "--key-file", "-", partition, COFFRE], Some(phrase), false)?;
    s.courir(&["udevadm", "settle", "-t", "15"], None, true)?;
    Ok(format!("/dev/mapper/{COFFRE}"))
}

pub fn partitionner(s: &mut dyn Systeme, op: &Operation, phrase: Option<&str>, secours: Option<&str>) -> Result<Creees, Arret> {
    if op.boot_debut_mio.is_some() != phrase.is_some() {
        return arret("plan contradictoire : rien n'a été touché");
    }
    let disque = op.disque.as_str();
    let secteur = s.courir(&["blockdev", "--getss", disque], None, false)?.stdout.trim().to_string();
    let secteur: u64 = match secteur.as_str() {
        "512" | "1024" | "2048" | "4096" => secteur.parse().unwrap_or(512),
        _ => return arret("la taille des secteurs de ce disque est illisible : rien n'a été touché"),
    };
    let secteurs = |mio: u64| mio * MIO / secteur;
    // udev rouvre ce qui vient de changer ; sfdisk, pendant ce temps, répond
    // « disque occupé »… sur un disque déjà effacé.
    fn laisser_udev_finir(s: &mut dyn Systeme) -> Result<(), Arret> {
        s.courir(&["udevadm", "settle", "-t", "15"], None, true).map(|_| ())
    }

    if let Some(r) = &op.reduire {
        reduire_windows(s, disque, secteur, r)?;
    }
    avance(s, if op.reduire.is_some() { 4.0 } else { 3.0 }, "Préparation des partitions");
    if op.effacer {
        for p in &op.partent {
            s.courir(&["wipefs", "-a", "-f", p], None, true)?;
        }
        s.courir(&["wipefs", "-a", "-f", disque], None, false)?;
        laisser_udev_finir(s)?;
    } else {
        let mut numeros: Vec<u32> = Vec::new();
        for p in &op.partent {
            match numero(p) {
                Some(n) => numeros.push(n),
                None => return arret("une partition à supprimer est illisible"),
            }
        }
        numeros.sort_unstable_by(|a, b| b.cmp(a));
        for n in numeros {
            s.courir(&["sfdisk", "--delete", disque, &n.to_string()], None, false)?;
            laisser_udev_finir(s)?;
        }
    }
    let mut lignes = Vec::new();
    if op.table_neuve {
        lignes.push("label: gpt".to_string());
        lignes.push(format!("first-lba: {}", secteurs(1)));
    }
    if op.efi.is_none() {
        let debut = op.efi_debut_mio.unwrap_or(1);
        lignes.push(format!("start={}, size={}, type={TYPE_EFI}, name=\"ESP\"", secteurs(debut), secteurs(EFI_MIO)));
    }
    if let Some(debut) = op.boot_debut_mio {
        lignes.push(format!("start={}, size={}, type={TYPE_LINUX}, name=\"grenOS-demarrage\"", secteurs(debut), secteurs(BOOT_MIO)));
    }
    lignes.push(format!("start={}, size={}, type={TYPE_LINUX}, name=\"grenOS\"", secteurs(op.racine_debut_mio), secteurs(op.racine_mio)));
    let commande: Vec<&str> = if op.table_neuve {
        vec!["sfdisk", "--wipe", "always", "--wipe-partitions", "always", disque]
    } else {
        vec!["sfdisk", "--append", "--wipe-partitions", "always", disque]
    };
    s.courir(&commande, Some(&(lignes.join("\n") + "\n")), false)?;
    s.courir(&["partx", "-u", disque], None, true)?;
    s.courir(&["udevadm", "settle", "-t", "15"], None, true)?;
    let dev_efi = match &op.efi {
        Some(e) => e.clone(),
        None => s.partition_au_debut(disque, op.efi_debut_mio.unwrap_or(1))?,
    };
    let dev_boot = match op.boot_debut_mio {
        Some(debut) => Some(s.partition_au_debut(disque, debut)?),
        None => None,
    };
    let dev_racine = s.partition_au_debut(disque, op.racine_debut_mio)?;
    // L'explorateur a pu rouvrir une partition en la voyant apparaître.
    fermer(s, disque)?;
    avance(s, 5.0, "Formatage");
    if op.efi.is_none() {
        s.courir(&["mkfs.vfat", "-F", "32", "-n", "ESP", &dev_efi], None, false)?;
    }
    if let Some(boot) = &dev_boot {
        s.courir(&["mkfs.ext4", "-F", "-q", "-L", "grenOS-boot", boot], None, false)?;
    }
    let (racine, coffre) = match phrase {
        Some(p) => (chiffrer(s, &dev_racine, p, secours)?, Some(dev_racine)),
        None => (dev_racine, None),
    };
    s.courir(&["mkfs.ext4", "-F", "-q", "-L", "grenOS", &racine], None, false)?;
    Ok(Creees { efi: dev_efi, boot: dev_boot, racine, coffre })
}

// ---------------------------------------------------------------- le système

/// Ce chemin tel que le disque installé le voit. Un lien absolu y repart de
/// SA racine : suivi d'ici, il ferait écrire root sur le système qui tourne.
pub fn chemin_du_disque(cible: &Path, chemin: &str) -> Result<PathBuf, Arret> {
    let mut restent: std::collections::VecDeque<String> = chemin.split('/').map(String::from).collect();
    let mut faits: Vec<String> = Vec::new();
    let mut liens = 0;
    while let Some(nom) = restent.pop_front() {
        if nom.is_empty() || nom == "." {
            continue;
        }
        if nom == ".." {
            faits.pop();
            continue;
        }
        let ici = faits.iter().fold(cible.to_path_buf(), |c, f| c.join(f)).join(&nom);
        let Ok(vers) = std::fs::read_link(&ici) else {
            faits.push(nom);
            continue;
        };
        liens += 1;
        if liens > 40 {
            return arret(format!("{chemin} tourne en rond sur le disque installé"));
        }
        let vers = vers.to_string_lossy().into_owned();
        if vers.starts_with('/') {
            faits.clear();
        }
        for (i, m) in vers.split('/').enumerate() {
            restent.insert(i, m.to_string());
        }
    }
    Ok(faits.iter().fold(cible.to_path_buf(), |c, f| c.join(f)))
}

/// Ce que faisait l'étape « grubcfg » de Calamares : le menu dit grenOS, et
/// le démarrage montre notre chargement, pas des lignes techniques.
pub fn habiller_grub(texte: &str) -> String {
    let mut lignes: Vec<String> = texte.lines().map(String::from).collect();
    for (cle, valeur) in [("GRUB_DISTRIBUTOR", "'grenOS'"), ("GRUB_CMDLINE_LINUX_DEFAULT", "\"quiet splash\"")] {
        let ligne = format!("{cle}={valeur}");
        let prefixe = format!("{cle}=");
        let mut vu = false;
        for l in lignes.iter_mut().filter(|l| l.starts_with(&prefixe)) {
            *l = ligne.clone();
            vu = true;
        }
        if !vu {
            while lignes.last().is_some_and(|l| l.trim().is_empty()) {
                lignes.pop();
            }
            lignes.push(ligne);
        }
    }
    lignes.join("\n") + "\n"
}

/// Comme l'étape « networkcfg » : un Wi-Fi réservé au compte de la clé
/// serait invisible au compte du disque.
pub fn reseau_pour(texte: &str, login: &str) -> String {
    let mut fin = String::with_capacity(texte.len());
    for morceau in texte.split_inclusive('\n') {
        match morceau.strip_prefix("permissions=user:") {
            Some(reste) => {
                let coupe = reste.find([':', ';', '\n']).unwrap_or(reste.len());
                if coupe == 0 {
                    fin.push_str(morceau);
                } else {
                    fin.push_str("permissions=user:");
                    fin.push_str(login);
                    fin.push_str(&reste[coupe..]);
                }
            }
            None => fin.push_str(morceau),
        }
    }
    fin
}

fn monter(s: &mut dyn Systeme, montes: &mut Vec<PathBuf>, options: &[&str], chemin: &Path) -> Result<(), Arret> {
    std::fs::create_dir_all(chemin).map_err(|e| Arret(format!("{} : {e}", chemin.display())))?;
    let c = chemin.to_string_lossy().into_owned();
    let mut commande = vec!["mount"];
    commande.extend_from_slice(options);
    commande.push(&c);
    s.courir(&commande, None, false)?;
    montes.push(chemin.to_path_buf());
    Ok(())
}

fn monter_chroot(s: &mut dyn Systeme, cible: &Path, montes: &mut Vec<PathBuf>) -> Result<(), Arret> {
    let liste: [(&[&str], &str); 6] = [
        (&["-t", "proc", "proc"], "proc"),
        (&["-t", "sysfs", "sys"], "sys"),
        (&["--bind", "/dev"], "dev"),
        (&["--bind", "/dev/pts"], "dev/pts"),
        (&["-t", "tmpfs", "tmpfs"], "run"),
        (&["--bind", "/run/udev"], "run/udev"),
    ];
    for (options, ou) in liste {
        let chemin = chemin_du_disque(cible, ou)?;
        monter(s, montes, options, &chemin)?;
    }
    let efivars = Path::new("/sys/firmware/efi/efivars");
    if std::fs::read_dir(efivars).is_ok_and(|mut d| d.next().is_some()) {
        let chemin = chemin_du_disque(cible, "/sys/firmware/efi/efivars")?;
        monter(s, montes, &["-t", "efivarfs", "efivarfs"], &chemin)?;
    }
    Ok(())
}

fn ecrire(chemin: &Path, texte: &str, mode: u32) -> Result<(), Arret> {
    crate::commun::ecrire(chemin, texte, mode).map_err(|e| Arret(format!("{} : {e}", chemin.display())))
}

/// Le compte d'UID 1000 déjà dans /etc/passwd du disque, s'il y en a un.
fn compte_1000(passwd: &str) -> Option<String> {
    passwd.lines().find_map(|l| {
        let c: Vec<&str> = l.split(':').collect();
        (c.len() > 2 && c[2] == "1000" && !c[0].is_empty()).then(|| c[0].to_string())
    })
}

pub fn configurer(s: &mut dyn Systeme, cible: &Path, creees: &Creees, choisi: &Choisi) -> Result<(), Arret> {
    let c = cible.to_string_lossy().into_owned();
    macro_rules! dedans {
        ($entree:expr, $tolerer:expr, $($a:expr),+) => {
            s.courir(&["chroot", &c, $($a),+], $entree, $tolerer)
        };
    }
    let du_disque = |chemin: &str| chemin_du_disque(cible, chemin);

    avance(s, 76.0, "Réglages du système");
    // Celui de dbus d'abord : systemd le recopierait, et toutes les machines
    // installées auraient l'identifiant de l'image.
    for dossier in ["etc", "var/lib/dbus"] {
        let _ = std::fs::remove_file(du_disque(dossier)?.join("machine-id"));
    }
    dedans!(None, false, "systemd-machine-id-setup")?;
    s.lier("/etc/machine-id", &du_disque("var/lib/dbus")?.join("machine-id"))?;

    // -p : lu sur le disque, jamais dans le cache de blkid (l'ancien système
    // de fichiers y est encore : fstab chercherait une partition disparue).
    let uuid = |s: &mut dyn Systeme, dev: &str| -> Result<String, Arret> {
        match s.courir(&["blkid", "-p", "-s", "UUID", "-o", "value", dev], None, false)?.stdout.trim() {
            "" => arret("les nouvelles partitions n'ont pas d'identifiant"),
            u => Ok(u.to_string()),
        }
    };
    let uuid_efi = uuid(s, &creees.efi)?;
    // Chiffré : la racine se nomme par son coffre, que l'image de démarrage ouvre
    // d'après crypttab. « initramfs » : elle le prend même si elle ne devine pas,
    // d'ici, que c'est la racine. « discard » : sans lui, un SSD chiffré ne sait
    // plus quelles cases sont libres et ralentit avec le temps. « keyscript » :
    // la demande en français (grenos-phrase). « tries=0 » : autant d'essais qu'il
    // faut ; après trois, Debian laissait devant une ligne de commande.
    let (source_racine, ligne_boot) = match (&creees.coffre, &creees.boot) {
        (Some(coffre), Some(boot)) => {
            let u = uuid(s, coffre)?;
            ecrire(&du_disque("etc/crypttab")?, &format!(
                "# Écrit par l'installateur de grenOS.\n{COFFRE} UUID={u} none luks,discard,initramfs,tries=0,keyscript={DEMANDE}\n"), 0o600)?;
            // L'image de démarrage porte le clavier choisi, pour taper la phrase ;
            // et elle ne se lit que par root.
            ecrire(&du_disque("etc/initramfs-tools/conf.d/grenos-chiffrement")?, "KEYMAP=y\nUMASK=0077\n", 0o644)?;
            (format!("/dev/mapper/{COFFRE}"), format!("UUID={} /boot ext4 defaults,noatime 0 2\n", uuid(s, boot)?))
        }
        _ => (format!("UUID={}", uuid(s, &creees.racine)?), String::new()),
    };
    ecrire(&du_disque("etc/fstab")?, &format!(
        "# Écrit par l'installateur de grenOS.\n\
         {source_racine} / ext4 defaults,noatime,errors=remount-ro 0 1\n\
         {ligne_boot}\
         UUID={uuid_efi} /boot/efi vfat defaults,nofail,umask=0077,x-systemd.device-timeout=10s 0 2\n"), 0o644)?;
    ecrire(&du_disque("etc/hostname")?, "grenos\n", 0o644)?;
    ecrire(&du_disque("etc/hosts")?,
        "127.0.0.1\tlocalhost\n127.0.1.1\tgrenos\n::1\tlocalhost ip6-localhost ip6-loopback\nff02::1\tip6-allnodes\nff02::2\tip6-allrouters\n", 0o644)?;

    let login = choisi.login.as_str();
    if let Some(deja) = compte_1000(&crate::commun::lire(du_disque("etc/passwd")?)) {
        if deja != login {
            let maison = format!("/home/{login}");
            dedans!(None, false, "usermod", "-l", login, "-d", &maison, "-m", &deja)?;
            dedans!(None, false, "groupmod", "-n", login, &deja)?;
        }
        dedans!(None, false, "usermod", "-c", &choisi.nom, login)?;
    } else {
        // gamemode : appliquer-systeme n'y met que les comptes déjà là ; celui-ci
        // naît après, et GameMode échouerait en silence.
        let voulus = ["cdrom", "floppy", "sudo", "audio", "dip", "video", "plugdev", "netdev",
                      "lpadmin", "scanner", "bluetooth", "autologin", "gamemode"];
        let groupes = crate::commun::lire(du_disque("etc/group")?);
        let presents: Vec<&str> = voulus.iter().copied().filter(|g| groupes.lines().any(|l| l.starts_with(&format!("{g}:")))).collect();
        let liste = presents.join(",");
        let mut commande = vec!["chroot", &c, "useradd", "-m", "-u", "1000", "-U", "-s", "/bin/bash", "-c", &choisi.nom];
        if !presents.is_empty() {
            commande.extend(["-G", &liste]);
        }
        commande.push(login);
        s.courir(&commande, None, false)?;
    }
    // grenos-compte règle d'un coup le mot de passe, l'ouverture automatique
    // et l'administration, comme les Réglages.
    let compte = "/usr/lib/grenos/grenos-compte";
    let entree = format!("{}\n", choisi.mot_de_passe);
    let ouverture = if choisi.ouverture_auto { "auto" } else { "demander" };
    dedans!(Some(&entree), false, compte, "definir", login, ouverture)?;
    dedans!(None, false, "passwd", "-l", "root")?; // comme Calamares (setRootPassword: false)

    s.lier(&format!("/usr/share/zoneinfo/{}", choisi.fuseau), &du_disque("etc")?.join("localtime"))?;
    ecrire(&du_disque("etc/timezone")?, &format!("{}\n", choisi.fuseau), 0o644)?;
    ecrire(&du_disque("etc/grenos/preinstallation")?, &format!(
        "# Choisi dans l'installateur : l'assistant du premier démarrage le reprend.\n\
         login={login}\nnom={}\nmachine=grenos\nclavier={}\nvariante={}\nfuseau={}\n",
        choisi.nom, choisi.disposition, choisi.variante, choisi.fuseau), 0o644)?;

    ecrire(&du_disque("etc/default/locale")?, "LANG=fr_FR.UTF-8\n", 0o644)?;
    if !dedans!(None, true, "locale", "-a")?.stdout.to_lowercase().contains("fr_fr.utf8") {
        let chemin = du_disque("etc/locale.gen")?;
        let avant = crate::commun::lire(&chemin);
        ecrire(&chemin, &format!("{}\nfr_FR.UTF-8 UTF-8\n", avant.trim_end_matches('\n')), 0o644)?;
        dedans!(None, true, "locale-gen")?;
    }
    ecrire(&du_disque("etc/default/keyboard")?, &format!(
        "XKBMODEL=\"pc105\"\nXKBLAYOUT=\"{}\"\nXKBVARIANT=\"{}\"\nXKBOPTIONS=\"\"\nBACKSPACE=\"guess\"\n",
        choisi.disposition, choisi.variante), 0o644)?;

    // Le Wi-Fi choisi pendant la session de la clé suit sur le disque.
    if !s.en_essai() {
        for (nom, contenu) in s.reseaux() {
            let chemin = du_disque(&format!("/etc/NetworkManager/system-connections/{nom}"))?;
            ecrire(&chemin, &reseau_pour(&contenu, login), 0o600)?;
        }
    }
    Ok(())
}

/// Un script d'étape, depuis un fichier : par l'entrée standard, un de ses
/// enfants pourrait avaler les lignes qui restent.
fn jouer(s: &mut dyn Systeme, texte: &str) -> Result<(), Arret> {
    let dossier = s.dossier_temporaire("grenos-etape-")?;
    let fichier = dossier.join("etape.sh");
    ecrire(&fichier, texte, 0o600)?;
    let f = fichier.to_string_lossy().into_owned();
    let r = s.courir(&["bash", &f], None, false);
    let _ = std::fs::remove_dir_all(&dossier);
    r.map(|_| ())
}

fn demarrage(s: &mut dyn Systeme, cible: &Path) -> Result<(), Arret> {
    avance(s, 80.0, "Chargeur de démarrage");
    // bootloader-config (le nôtre) : /etc/default/grub, /boot/grub, et le
    // choix d'affichage de la clé qui suit sur le disque.
    let config = s.aide(cible, "calamares-bootloader-config")?;
    jouer(s, &config)?;
    let grub = chemin_du_disque(cible, "etc/default/grub")?;
    ecrire(&grub, &habiller_grub(&crate::commun::lire(&grub)), 0o644)?;
    let c = cible.to_string_lossy().into_owned();
    let mut arguments = vec!["chroot", &c, "/usr/lib/grenos/grenos-grub-install", "--target=x86_64-efi",
                             "--efi-directory=/boot/efi", "--bootloader-id=debian", "--force"];
    if std::env::var_os("GRENOS_SANS_NVRAM").is_some_and(|v| !v.is_empty()) {
        arguments.push("--no-nvram");
    }
    s.courir(&arguments, None, false)?;
    s.courir(&["chroot", &c, "grub-mkconfig", "-o", "/boot/grub/grub.cfg"], None, false)?;
    Ok(())
}

/// Les paquets de packages.conf, sous « try_remove: ».
pub fn a_retirer(texte: &str) -> Vec<String> {
    let Some((_, apres)) = texte.split_once("try_remove:") else { return Vec::new() };
    // Comme `^\s*-\s+([a-z0-9][a-z0-9+.-]+)\s*$` : un tiret, au moins une
    // espace, un nom de paquet de deux signes ou plus.
    apres.lines().filter_map(|l| {
        let reste = l.trim_start().strip_prefix('-')?;
        if !reste.starts_with(char::is_whitespace) {
            return None;
        }
        let nom = reste.trim();
        let bon = nom.len() >= 2
            && nom.chars().next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && nom.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+.-".contains(c));
        bon.then(|| nom.to_string())
    }).collect()
}

fn finir(s: &mut dyn Systeme, cible: &Path) -> Result<(), Arret> {
    // Lu AVANT le retrait : calamares-settings-debian emporte ce script.
    let sources = s.aide(cible, "calamares-sources-final")?;
    let retrait = "Retrait de ce qui ne sert qu'à la clé";
    avance(s, 86.0, retrait);
    let paquets = a_retirer(&crate::commun::lire(chemin_du_disque(cible, "usr/share/grenos/packages.conf")?));
    let c = cible.to_string_lossy().into_owned();
    for (i, paquet) in paquets.iter().enumerate() {
        avance(s, 86.0 + 6.0 * i as f64 / paquets.len() as f64, &format!("{retrait} — {} sur {}", i + 1, paquets.len()));
        s.courir(&["chroot", &c, "apt-get", "--purge", "-q", "-y", "remove", paquet], None, true)?;
    }
    avance(s, 92.0, "Image de démarrage");
    s.courir(&["chroot", &c, "update-initramfs", "-k", "all", "-c", "-t"], None, false)?;
    jouer(s, &sources)?;

    avance(s, 97.0, "Vérification");
    for paquet in ["grenos-systeme", "grenos-desktop"] {
        let etat = s.courir(&["chroot", &c, "dpkg-query", "-W", "-f=${Status}", paquet], None, true)?.stdout;
        if etat.trim() != "install ok installed" {
            return arret(format!("{paquet} manque sur le disque installé"));
        }
    }
    for fichier in ["boot/efi/EFI/debian/shimx64.efi", "boot/efi/EFI/debian/grubx64.efi", "boot/grub/grub.cfg"] {
        if !cible.join(fichier).is_file() {
            return arret(format!("le démarrage est incomplet ({fichier} manque)"));
        }
    }
    let initrd = std::fs::read_dir(cible.join("boot")).map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("initrd.img-"))).unwrap_or(false);
    if !initrd {
        return arret("l'image de démarrage du noyau manque");
    }
    Ok(())
}

fn demonter(s: &mut dyn Systeme, montes: &[PathBuf]) {
    for chemin in montes.iter().rev() {
        let c = chemin.to_string_lossy().into_owned();
        if s.courir(&["umount", &c], None, true).map(|r| r.code).unwrap_or(1) != 0 {
            let _ = s.courir(&["umount", "-l", &c], None, true);
        }
    }
    let _ = s.courir(&["sync"], None, true);
}

fn refermer_coffre(s: &mut dyn Systeme, chiffre: bool) {
    if chiffre {
        let _ = s.courir(&["cryptsetup", "close", COFFRE], None, true);
    }
}

/// `/boot` passe du coffre à sa partition en clair, APRÈS la copie. Le monter
/// avant ferait échouer la copie (vu en CI le 1er janvier 2027) : l'image porte
/// le noyau une seule fois, sous deux noms, dans /boot et dans /usr/lib/modules,
/// et un lien ne passe pas d'une partition à l'autre.
fn sortir_boot(s: &mut dyn Systeme, cible: &Path, partition: &str) -> Result<(), Arret> {
    let dedans = cible.join("boot");
    let ailleurs = s.dossier_temporaire("grenos-boot-")?;
    let (source, a) = (format!("{}/.", dedans.to_string_lossy()), ailleurs.to_string_lossy().into_owned());
    s.courir(&["mount", partition, &a], None, false)?;
    let copie = s.courir(&["cp", "-a", &source, &a], None, false);
    s.courir(&["umount", &a], None, false)?;
    let _ = std::fs::remove_dir(&ailleurs);
    copie?;
    // Seulement une fois la copie réussie. Un noyau resté ici serait caché sous
    // la partition : de la place perdue, que les mises à jour ne verraient plus.
    std::fs::remove_dir_all(&dedans).and_then(|_| std::fs::create_dir(&dedans)).map_err(|e| Arret(format!("{} : {e}", dedans.display())))
}

/// L'image de démarrage sait-elle demander la phrase ? Sans cryptsetup, ou sans
/// le coffre dans sa liste, le PC ne redémarrerait jamais : on le dit ici, tant
/// que la clé est branchée.
fn verifier_coffre(s: &mut dyn Systeme, cible: &Path) -> Result<(), Arret> {
    let c = cible.to_string_lossy().into_owned();
    let noms: Vec<String> = std::fs::read_dir(cible.join("boot")).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("initrd.img-")).collect()).unwrap_or_default();
    for nom in noms {
        let liste = s.courir(&["chroot", &c, "lsinitramfs", &format!("/boot/{nom}")], None, false)?.stdout;
        if !["sbin/cryptsetup", "cryptroot/crypttab", "cryptsetup/askpass", "grenos/grenos-phrase"].iter().all(|f| liste.contains(f)) {
            return arret("l'image de démarrage ne sait pas ouvrir le disque chiffré");
        }
    }
    Ok(())
}

/// Tout ce qui suit, jusqu'à « la première écriture », ne fait que lire.
pub fn verifier(s: &mut dyn Systeme, plan: &Value) -> Result<(Operation, Choisi, Vec<String>), Arret> {
    let voulu = plan.get("disque").and_then(Value::as_str).unwrap_or_default();
    let Some((_, disque)) = disques(s)?.into_iter().find(|(_, d)| d.dev == voulu) else {
        return arret("ce disque ne peut pas recevoir grenOS (absent, ou c'est la clé) : rien n'a été touché");
    };
    let op = calculer(&disque, plan)?;
    let noms = s.noms_systeme();
    let choisi = verifier_reglages(plan, &noms, &|f| s.fuseau_existe(f))?;
    let images = s.images()?;
    Ok((op, choisi, images))
}

pub fn installer(s: &mut dyn Systeme, plan: &Value) -> Result<(), Arret> {
    if !s.est_root() {
        return arret("l'installation demande les droits d'administrateur");
    }
    if !s.en_direct() {
        return arret("grenOS s'installe depuis sa clé : démarre sur la clé");
    }
    if !s.en_uefi() {
        return arret("ce PC a démarré en mode BIOS : redémarre sur la clé en choisissant « UEFI »");
    }
    s.un_seul()?; // gardé jusqu'à la fin du programme

    let (op, choisi, images) = verifier(s, plan)?;
    if !s.en_essai() {
        for nom in ["calamares-bootloader-config", "calamares-sources-final"] {
            s.aide(Path::new(""), nom)?; // absents : on le saurait sinon le disque déjà effacé
        }
    }
    s.courir(&["systemctl", "stop", "grenos-windows.service"], None, true)?;
    avance(s, 1.0, "Fermeture du disque");
    fermer(s, &op.disque)?;
    if let Some(efi) = &op.efi {
        s.place_dans_efi(efi)?;
    }
    s.noter(&format!("plan verifie : {}", serde_json::to_string(&op).unwrap_or_default()));
    let _ = std::fs::remove_file(MARQUE_REUSSIE);

    // ---- La première écriture.
    let creees = match partitionner(s, &op, choisi.phrase.as_deref(), choisi.secours.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            // Un coffre resté ouvert rendrait le disque « occupé » : impossible
            // de recommencer sans redémarrer.
            refermer_coffre(s, choisi.phrase.is_some());
            return Err(e);
        }
    };
    s.montages_a_part()?;
    // « calamares » : nos scripts y reconnaissent le chroot.
    let cible = s.dossier_temporaire("calamares-root-grenos-")?;
    let mut montes = Vec::new();
    let resultat = (|| -> Result<(), Arret> {
        monter(s, &mut montes, &[&creees.racine], &cible)?;
        s.copier(&cible, &images)?;
        if let Some(boot) = &creees.boot {
            sortir_boot(s, &cible, boot)?;
            monter(s, &mut montes, &[boot], &cible.join("boot"))?;
        }
        // Après la copie : le FAT refuse les droits que unsquashfs voudrait
        // poser sur /boot/efi.
        let efi = chemin_du_disque(&cible, "boot/efi")?;
        monter(s, &mut montes, &[&creees.efi], &efi)?;
        monter_chroot(s, &cible, &mut montes)?;
        configurer(s, &cible, &creees, &choisi)?;
        demarrage(s, &cible)?;
        finir(s, &cible)?;
        if choisi.phrase.is_some() {
            verifier_coffre(s, &cible)?;
        }
        avance(s, 98.0, "Écriture sur le disque");
        s.courir(&["sync"], None, false)?;
        Ok(())
    })();
    demonter(s, &montes);
    refermer_coffre(s, choisi.phrase.is_some());
    resultat?;
    let _ = crate::commun::ecrire(MARQUE_REUSSIE, &format!("{}\n", op.disque), 0o644);
    avance(s, 100.0, "grenOS est installé");
    s.annoncer("FINI");
    Ok(())
}
