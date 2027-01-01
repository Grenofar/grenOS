//! Le moteur sur des machines factices (22 novembre, en Rust le 9 décembre).
//!
//! Ce moteur efface des disques. L'essai ne touche à AUCUN disque : chaque
//! commande est notée au lieu d'être lancée. Il exige deux choses :
//!   - un refus, quelle qu'en soit la raison, n'a RIEN écrit ;
//!   - un plan accepté n'écrit que sur le disque choisi, aux bornes choisies.
//! La machine de départ est celle de Grenofar le 22 novembre : Samsung vide,
//! Windows sur le Kingston, 2 To en MBR, clé grenOS à partition « active ».

use super::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const BASE_MS: &str = "ebd0a0a2-b9e5-4433-87c0-68b6b72699c7";
const SAMSUNG: u64 = 250059350016;
const KINGSTON: u64 = 1000204886016;
const HDD: u64 = 2000398934016;
const CLE: u64 = 7747928064;

fn disque(chemin: &str, octets: u64, modele: &str, pttype: Option<&str>, enfants: Vec<Value>) -> Value {
    json!({"path": chemin, "type": "disk", "size": octets, "model": modele, "serial": modele,
           "tran": "sata", "rota": false, "ro": false, "fstype": null, "pttype": pttype,
           "mountpoints": [null], "children": enfants})
}

fn part(chemin: &str, fs: Option<&str>) -> Value {
    json!({"path": chemin, "type": "part", "fstype": fs, "label": null, "mountpoints": [null], "children": []})
}

fn table(label: &str, parts: &[(&str, u64, u64, &str)], secteur: u64, octets: u64) -> Value {
    let mut t = json!({"label": label, "sectorsize": secteur, "partitions":
        parts.iter().map(|(n, d, s, sorte)| json!({"node": n, "start": d * MIO / secteur, "size": s * MIO / secteur, "type": sorte})).collect::<Vec<_>>()});
    if label == "gpt" {
        let marge = if secteur == 512 { 34 } else { 6 };
        t["firstlba"] = json!(marge);
        t["lastlba"] = json!(octets / secteur - marge);
    }
    t
}

struct Monde {
    blocs: Vec<Value>,
    tables: HashMap<String, Value>,
    commandes: Vec<(Vec<String>, Option<String>)>,
    collant: HashSet<String>,
    images: Vec<String>,
    efi_pleine: bool,
    secteur: u64,
    /// ntfsresize --info : le minimum en octets, ou son refus.
    ntfs: HashMap<String, Result<u64, String>>,
    /// Ce que rendent certaines commandes (blkid, locale -a…).
    reponses: Vec<(Vec<String>, String)>,
    essai: bool,
    /// Les commandes qui échouent.
    ratent: Vec<String>,
}

impl Monde {
    fn machine() -> Self {
        let mut kingston = disque("/dev/nvme0n1", KINGSTON, "KINGSTON SNV3S1000G", Some("gpt"), vec![
            part("/dev/nvme0n1p1", Some("vfat")), part("/dev/nvme0n1p2", None),
            part("/dev/nvme0n1p3", Some("ntfs")), part("/dev/nvme0n1p4", Some("ntfs"))]);
        kingston["tran"] = json!("nvme");
        let mut hdd = disque("/dev/sdb", HDD, "ST2000DL003-9VT166", Some("dos"), vec![part("/dev/sdb1", Some("ntfs"))]);
        hdd["rota"] = json!(true);
        let mut cle = disque("/dev/sdd", CLE, "USB DISK 2.0", Some("dos"), vec![part("/dev/sdd1", Some("vfat"))]);
        cle["children"][0]["mountpoints"] = json!(["/run/live/medium"]);
        cle["tran"] = json!("usb");
        let mut tables = HashMap::new();
        tables.insert("/dev/sdb".into(), table("dos", &[("/dev/sdb1", 1, 1907727, "7")], 512, HDD));
        tables.insert("/dev/sdd".into(), table("dos", &[("/dev/sdd1", 1, 7387, "c")], 512, CLE));
        tables.insert("/dev/nvme0n1".into(), table("gpt", &[
            ("/dev/nvme0n1p1", 1, 200, TYPE_EFI),
            ("/dev/nvme0n1p2", 201, 16, TYPE_MSR),
            ("/dev/nvme0n1p3", 217, 952700, BASE_MS),
            ("/dev/nvme0n1p4", 952917, 944, TYPE_SECOURS_WINDOWS)], 512, KINGSTON));
        let mut ntfs = HashMap::new();
        // Windows occupe 180 Gio de ses 930 ; la partition de secours, 500 Mio.
        ntfs.insert("/dev/nvme0n1p3".to_string(), Ok(180 * 1024 * MIO));
        ntfs.insert("/dev/nvme0n1p4".to_string(), Ok(500 * MIO));
        Monde {
            blocs: vec![disque("/dev/sda", SAMSUNG, "Samsung SSD 860 EVO 250GB", None, vec![]), hdd, cle, kingston],
            tables, commandes: Vec::new(), collant: HashSet::new(),
            images: vec!["/run/live/medium/live/filesystem.squashfs".into()],
            efi_pleine: false, secteur: 512, ntfs, reponses: Vec::new(), essai: false, ratent: Vec::new(),
        }
    }

    /// Le Samsung avec les restes d'une installation : 3 partitions Linux.
    fn avec_partitions(mut self, efi: bool) -> Self {
        let d = &mut self.blocs[0];
        d["pttype"] = json!("gpt");
        d["children"] = json!([part("/dev/sda1", Some(if efi { "vfat" } else { "ext4" })), part("/dev/sda2", Some("ext4")), part("/dev/sda3", Some("ext4"))]);
        d["children"][2]["label"] = json!("grenOS");
        self.tables.insert("/dev/sda".into(), table("gpt", &[
            ("/dev/sda1", 1, 5325, if efi { TYPE_EFI } else { TYPE_LINUX }),
            ("/dev/sda2", 5326, 9728, TYPE_LINUX),
            ("/dev/sda3", 15054, 223400, TYPE_LINUX)], 512, SAMSUNG));
        self
    }

    fn disque(&mut self, chemin: &str) -> Disque {
        disques(self).unwrap().into_iter().map(|(_, d)| d).find(|d| d.dev == chemin).unwrap()
    }

    fn ecritures(&self) -> Vec<&Vec<String>> {
        self.commandes.iter().map(|(c, _)| c)
            .filter(|c| c[0] == "wipefs" || c[0] == "cryptsetup" || c[0].starts_with("mkfs") || (c[0] == "sfdisk" && !c.contains(&"-J".to_string()))
                || (c[0] == "ntfsresize" && !c.contains(&"--no-action".to_string()) && !c.contains(&"--info".to_string())))
            .collect()
    }

    fn refuse(&mut self, plan: Value) -> String {
        match installer(self, &plan) {
            Err(e) => {
                assert!(self.ecritures().is_empty(), "refus ({e}) APRÈS avoir écrit : {:?}", self.ecritures());
                e.0
            }
            Ok(()) => panic!("le plan aurait dû être refusé"),
        }
    }

    fn ecrit(&mut self, plan: Value) -> Operation {
        let d = self.disque(plan["disque"].as_str().unwrap());
        let op = calculer(&d, &plan).unwrap();
        let phrase = plan.pointer("/chiffrement/phrase").and_then(Value::as_str);
        let secours = plan.pointer("/chiffrement/secours").and_then(Value::as_str);
        let creees = partitionner(self, &op, phrase, secours).unwrap();
        assert_eq!(creees.coffre.is_some(), phrase.is_some());
        op
    }

    fn demonter(blocs: &mut [Value], ou: &str) {
        for b in blocs.iter_mut() {
            if let Some(l) = b.get_mut("mountpoints").and_then(Value::as_array_mut) {
                l.retain(|m| m.as_str() != Some(ou));
            }
            if let Some(e) = b.get_mut("children").and_then(Value::as_array_mut) {
                Self::demonter(e, ou);
            }
        }
    }
}

impl Systeme for Monde {
    fn courir(&mut self, c: &[&str], entree: Option<&str>, _tolerer: bool) -> Result<Sortie, Arret> {
        let c: Vec<String> = c.iter().map(|s| s.to_string()).collect();
        self.commandes.push((c.clone(), entree.map(String::from)));
        if c[0] == "umount" && !self.collant.contains(c.last().unwrap()) {
            Self::demonter(&mut self.blocs, c.last().unwrap());
        }
        if self.ratent.contains(&c[0]) {
            return arret(format!("« {} » a échoué", c[0]));
        }
        let code = if c[0] == "pgrep" { 1 } else { 0 };
        let mut stdout = if c[0] == "blockdev" { format!("{}\n", self.secteur) } else { String::new() };
        for (debut, r) in &self.reponses {
            if c.iter().zip(debut).all(|(a, b)| a == b) || c.ends_with(debut) {
                stdout = r.clone();
            }
        }
        Ok(Sortie { code, stdout, stderr: String::new() })
    }
    fn blocs(&mut self) -> Result<Vec<Value>, Arret> {
        Ok(self.blocs.clone())
    }
    fn lire_table(&mut self, chemin: &str) -> Option<Value> {
        self.tables.get(chemin).cloned()
    }
    fn ntfs_minimum(&mut self, partition: &str) -> Result<u64, String> {
        self.ntfs.get(partition).cloned().unwrap_or_else(|| Err(raison_ntfs("")))
    }
    fn images(&mut self) -> Result<Vec<String>, Arret> {
        if self.images.is_empty() { arret("image illisible") } else { Ok(self.images.clone()) }
    }
    fn place_dans_efi(&mut self, _: &str) -> Result<(), Arret> {
        if self.efi_pleine { arret("pleine") } else { Ok(()) }
    }
    fn montages_a_part(&mut self) -> Result<(), Arret> {
        Ok(())
    }
    fn aide(&mut self, _: &Path, _: &str) -> Result<String, Arret> {
        Ok("exit 0".into())
    }
    fn en_essai(&self) -> bool {
        self.essai
    }
    fn en_direct(&self) -> bool {
        true
    }
    fn en_uefi(&self) -> bool {
        true
    }
    fn est_root(&self) -> bool {
        true
    }
    fn un_seul(&mut self) -> Result<(), Arret> {
        Ok(())
    }
    fn noter(&mut self, _: &str) {}
    fn annoncer(&mut self, _: &str) {}
    fn partition_au_debut(&mut self, d: &str, debut: u64) -> Result<String, Arret> {
        Ok(format!("{d}@{debut}"))
    }
    fn noms_systeme(&self) -> HashSet<String> {
        ["root", "audio", "sudo", "staff"].iter().map(|s| s.to_string()).collect()
    }
    fn fuseau_existe(&self, f: &str) -> bool {
        f == "Europe/Paris" || f == "America/Montreal"
    }
    fn lier(&mut self, vers: &str, _: &Path) -> Result<(), Arret> {
        self.commandes.push((vec!["lien".into(), vers.into()], None));
        Ok(())
    }
    fn copier(&mut self, _: &Path, _: &[String]) -> Result<(), Arret> {
        Ok(())
    }
    fn dossier_temporaire(&mut self, prefixe: &str) -> Result<PathBuf, Arret> {
        let d = std::env::temp_dir().join(format!("{prefixe}{}-{}", std::process::id(), self.commandes.len()));
        std::fs::create_dir_all(&d).unwrap();
        Ok(d)
    }
    fn reseaux(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

fn plan(d: &Disque, champs: Value) -> Value {
    let mut p = json!({"disque": d.dev, "empreinte": d.empreinte, "effacer": false,
        "supprimer": [], "zone_mio": null, "taille_mio": 0,
        "compte": {"login": "camille", "nom": "Camille", "mot_de_passe": "un-essai"},
        "clavier": {"disposition": "fr", "variante": ""},
        "fuseau": "Europe/Paris"});
    for (k, v) in champs.as_object().unwrap() {
        p[k] = v.clone();
    }
    p
}

fn devs(m: &mut Monde) -> Vec<String> {
    disques(m).unwrap().into_iter().map(|(_, d)| d.dev).collect()
}

// ------------------------------------------------------------- ce qui se voit

#[test]
fn la_cle_n_est_jamais_proposee() {
    let vus = devs(&mut Monde::machine());
    assert!(!vus.contains(&"/dev/sdd".into()) && vus.contains(&"/dev/sda".into()), "{vus:?}");
}

#[test]
fn le_disque_du_systeme_qui_tourne_n_est_jamais_propose_meme_sous_lvm() {
    let mut m = Monde::machine();
    m.blocs[3]["children"][2]["children"] = json!([{"path": "/dev/mapper/v-racine", "type": "lvm", "fstype": "ext4", "mountpoints": ["/"]}]);
    assert!(!devs(&mut m).contains(&"/dev/nvme0n1".into()));
}

#[test]
fn le_samsung_vide_un_seul_espace_libre() {
    let d = Monde::machine().disque("/dev/sda");
    let total = SAMSUNG / MIO;
    assert_eq!(d.etat, "vide");
    assert_eq!(d.libres, vec![Trou { debut_mio: 1, taille_mio: total - 2 }]);
}

#[test]
fn un_disque_formate_sans_table_n_est_pas_de_l_espace_libre() {
    let mut m = Monde::machine();
    m.blocs[0]["fstype"] = json!("exfat");
    let d = m.disque("/dev/sda");
    assert!(d.etat == "effacer" && d.libres.is_empty());
}

#[test]
fn une_table_illisible_n_est_pas_de_l_espace_libre() {
    let mut m = Monde::machine();
    m.blocs[0]["pttype"] = json!("gpt");
    let d = m.disque("/dev/sda");
    assert!(d.etat == "effacer" && d.libres.is_empty());
}

#[test]
fn le_2_to_en_mbr_ne_se_prend_qu_en_entier() {
    let d = Monde::machine().disque("/dev/sdb");
    assert!(d.etat == "effacer" && d.libres.is_empty() && d.partitions[0].genre == "windows");
    assert!(d.partitions[0].reductible_mio.is_none(), "un disque MBR ne se réduit pas");
}

#[test]
fn windows_est_reconnu_partition_par_partition() {
    let g: Vec<String> = Monde::machine().disque("/dev/nvme0n1").partitions.iter().map(|p| p.genre.clone()).collect();
    assert_eq!(g, ["efi", "microsoft", "windows", "microsoft"]);
}

#[test]
fn un_volume_chiffre_ouvert_rend_le_disque_intouchable() {
    let mut m = Monde::machine().avec_partitions(false);
    m.blocs[0]["children"][1]["children"] = json!([{"path": "/dev/mapper/secret", "type": "crypt", "fstype": "ext4"}]);
    let d = m.disque("/dev/sda");
    assert_eq!(d.etat, "occupe");
    m.refuse(plan(&d, json!({"effacer": true})));
}

#[test]
fn secteurs_de_4096_les_memes_mio() {
    let mut m = Monde::machine();
    m.blocs[0]["pttype"] = json!("gpt");
    m.blocs[0]["children"] = json!([part("/dev/sda1", Some("ext4"))]);
    m.tables.insert("/dev/sda".into(), table("gpt", &[("/dev/sda1", 1, 30000, TYPE_LINUX)], 4096, SAMSUNG));
    let d = m.disque("/dev/sda");
    assert!(d.partitions[0].fin_mio == 30001 && d.libres[0].debut_mio == 30001, "{d:?}");
}

// ------------------------------------------------------- un refus n'écrit rien

#[test]
fn trop_petit_refuse_avant_toute_suppression() {
    let mut m = Monde::machine().avec_partitions(false);
    let d = m.disque("/dev/sda");
    m.refuse(plan(&d, json!({"supprimer": ["/dev/sda2"], "zone_mio": 5326})));
}

#[test]
fn taille_plus_grande_que_l_espace_refusee() {
    let mut m = Monde::machine().avec_partitions(false);
    let d = m.disque("/dev/sda");
    m.refuse(plan(&d, json!({"supprimer": ["/dev/sda3"], "zone_mio": 15054, "taille_mio": 999999})));
}

#[test]
fn taille_illisible_texte_negative_booleen() {
    for t in [json!("60"), json!(-1), json!(true), json!(60.5)] {
        let mut m = Monde::machine();
        let d = m.disque("/dev/sda");
        m.refuse(plan(&d, json!({"zone_mio": 1, "taille_mio": t})));
    }
}

#[test]
fn espace_libre_qui_n_existe_pas() {
    let mut m = Monde::machine().avec_partitions(false);
    let d = m.disque("/dev/sda");
    m.refuse(plan(&d, json!({"supprimer": ["/dev/sda3"], "zone_mio": 1})));
}

#[test]
fn une_partition_d_un_autre_disque_dans_les_suppressions() {
    let mut m = Monde::machine().avec_partitions(false);
    let d = m.disque("/dev/sda");
    m.refuse(plan(&d, json!({"supprimer": ["/dev/nvme0n1p3"], "zone_mio": 15054})));
}

#[test]
fn la_cle_donnee_de_force_dans_le_plan() {
    Monde::machine().refuse(json!({"disque": "/dev/sdd", "empreinte": "x", "effacer": true}));
}

#[test]
fn sda_devenu_un_autre_disque_depuis_l_ecran() {
    let mut m = Monde::machine();
    let p = plan(&m.disque("/dev/sda"), json!({"effacer": true}));
    m.blocs[0]["model"] = json!("Un autre disque de 250 Go");
    m.blocs[0]["serial"] = json!("Un autre disque de 250 Go");
    m.refuse(p);
}

#[test]
fn une_partition_apparue_depuis_l_ecran() {
    let mut m = Monde::machine();
    let p = plan(&m.disque("/dev/sda"), json!({"effacer": true}));
    let mut m = m.avec_partitions(false);
    m.refuse(p);
}

#[test]
fn plan_sans_empreinte() {
    Monde::machine().refuse(json!({"disque": "/dev/sda", "effacer": true}));
}

#[test]
fn mbr_pas_de_suppression_a_l_unite() {
    let mut m = Monde::machine();
    let d = m.disque("/dev/sdb");
    m.refuse(plan(&d, json!({"supprimer": ["/dev/sdb1"], "zone_mio": 1})));
}

#[test]
fn image_illisible_sur_la_cle_rien_n_est_efface() {
    let mut m = Monde::machine();
    m.images.clear();
    let d = m.disque("/dev/sda");
    m.refuse(plan(&d, json!({"effacer": true})));
}

#[test]
fn partition_encore_utilisee_pas_de_demontage_force() {
    let mut m = Monde::machine().avec_partitions(false);
    m.blocs[0]["children"][1]["mountpoints"] = json!(["/media/reste"]);
    m.collant.insert("/media/reste".into());
    let d = m.disque("/dev/sda");
    m.refuse(plan(&d, json!({"effacer": true})));
    assert!(!m.commandes.iter().any(|(c, _)| c[0] == "umount" && c.contains(&"-l".to_string())));
}

#[test]
fn partition_efi_gardee_mais_pleine_rien_n_est_supprime() {
    let mut m = Monde::machine().avec_partitions(true);
    m.efi_pleine = true;
    let d = m.disque("/dev/sda");
    m.refuse(plan(&d, json!({"supprimer": ["/dev/sda3"], "zone_mio": 15054})));
}

#[test]
fn compte_refuse_systeme_reserve_injection() {
    for (login, nom) in [("root", "A"), ("audio", "A"), ("grenos", "A"), ("-x", "A"), ("a;reboot", "A"),
                         ("camille", "Cam:0:0"), ("camille", "Cam\nroot"), ("camille", "A,B"), ("", "A")] {
        let mut m = Monde::machine();
        let d = m.disque("/dev/sda");
        m.refuse(plan(&d, json!({"effacer": true, "compte": {"login": login, "nom": nom, "mot_de_passe": "un-essai"}})));
    }
}

#[test]
fn mot_de_passe_qui_glisserait_une_seconde_ligne() {
    // `null` et l'absence aussi : un grenOS installé a toujours un mot de passe.
    for mot in [json!("bon\nroot:pirate"), json!("a\rb"), json!(""), json!(12), Value::Null] {
        let mut m = Monde::machine();
        let d = m.disque("/dev/sda");
        m.refuse(plan(&d, json!({"effacer": true, "compte": {"login": "camille", "nom": "Camille", "mot_de_passe": mot}})));
    }
}

#[test]
fn clavier_ou_fuseau_invente() {
    for champs in [json!({"fuseau": "../../etc/shadow"}), json!({"fuseau": "Mars/Olympe"}), json!({"fuseau": null}),
                   json!({"clavier": {"disposition": "fr\"; reboot", "variante": ""}}), json!({"clavier": null}),
                   json!({"compte": null})] {
        let mut m = Monde::machine();
        let mut c = champs.clone();
        c["effacer"] = json!(true);
        let d = m.disque("/dev/sda");
        m.refuse(plan(&d, c));
    }
}

// ------------------------------------------------- un plan accepté écrit juste

fn entree_sfdisk(m: &Monde) -> String {
    m.commandes.iter().find(|(c, _)| c[0] == "sfdisk" && !c.contains(&"-N".to_string())).and_then(|(_, e)| e.clone()).unwrap()
}

#[test]
fn samsung_vide_tout_le_disque() {
    let mut m = Monde::machine();
    let d = m.disque("/dev/sda");
    let op = m.ecrit(plan(&d, json!({"effacer": true})));
    let total = SAMSUNG / MIO;
    assert!(op.racine_debut_mio == 513 && op.racine_mio == total - 1 - 513, "{op:?}");
    let texte = entree_sfdisk(&m);
    assert!(texte.contains("label: gpt") && texte.contains("first-lba: 2048"), "{texte}");
    assert!(texte.contains("start=2048, size=1048576") && texte.contains("start=1050624"), "{texte}");
    assert!(!texte.contains("MiB"), "avec une unité, sfdisk réaligne sur ce que le disque annonce");
}

#[test]
fn creer_pour_grenos_60_gio_dans_l_espace_libre() {
    let mut m = Monde::machine();
    let d = m.disque("/dev/sda");
    let op = m.ecrit(plan(&d, json!({"zone_mio": 1, "taille_mio": 60 * 1024})));
    assert!(op.racine_mio == 61440 && op.efi_debut_mio == Some(1) && op.table_neuve, "{op:?}");
}

#[test]
fn supprimer_deux_voisines_leur_place_ne_fait_qu_un_espace() {
    let mut m = Monde::machine().avec_partitions(false);
    let d = m.disque("/dev/sda");
    let op = m.ecrit(plan(&d, json!({"supprimer": ["/dev/sda2", "/dev/sda3"], "zone_mio": 5326})));
    let enleves: Vec<&String> = m.commandes.iter().filter(|(c, _)| c.len() > 1 && c[0] == "sfdisk" && c[1] == "--delete").map(|(c, _)| c.last().unwrap()).collect();
    assert_eq!(enleves, ["3", "2"]);
    assert!(op.racine_debut_mio == 5326 + 512 && !op.table_neuve);
    assert!(!m.commandes.iter().any(|(c, _)| c[0] == "wipefs"), "wipefs hors de « effacer »");
}

#[test]
fn la_partition_efi_du_meme_disque_est_gardee_jamais_formatee() {
    let mut m = Monde::machine().avec_partitions(true);
    let d = m.disque("/dev/sda");
    let op = m.ecrit(plan(&d, json!({"supprimer": ["/dev/sda3"], "zone_mio": 15054})));
    assert_eq!(op.efi.as_deref(), Some("/dev/sda1"));
    assert!(!m.commandes.iter().any(|(c, _)| c[0] == "mkfs.vfat"));
}

#[test]
fn sans_efi_sur_le_samsung_ni_celle_de_windows_ni_celle_de_la_cle() {
    let mut m = Monde::machine().avec_partitions(false);
    let d = m.disque("/dev/sda");
    let op = m.ecrit(plan(&d, json!({"supprimer": ["/dev/sda3"], "zone_mio": 15054})));
    assert!(op.efi.is_none() && op.efi_debut_mio == Some(15054), "{op:?}");
}

#[test]
fn un_plan_accepte_n_ecrit_que_sur_le_disque_choisi() {
    for champs in [json!({"effacer": true}), json!({"supprimer": ["/dev/sda3"], "zone_mio": 15054})] {
        let mut m = Monde::machine().avec_partitions(false);
        let d = m.disque("/dev/sda");
        m.ecrit(plan(&d, champs));
        for c in m.ecritures() {
            let vises: Vec<&String> = c.iter().filter(|a| a.starts_with("/dev/")).collect();
            assert!(!vises.is_empty() && vises.iter().all(|a| a.starts_with("/dev/sda")), "{c:?}");
        }
    }
}

#[test]
fn secteurs_de_4096_les_memes_bornes_dans_leurs_secteurs() {
    let mut m = Monde::machine();
    m.secteur = 4096;
    let d = m.disque("/dev/sda");
    m.ecrit(plan(&d, json!({"effacer": true})));
    let texte = entree_sfdisk(&m);
    assert!(texte.contains("first-lba: 256") && texte.contains("start=256, size=131072") && texte.contains("start=131328"), "{texte}");
}

#[test]
fn udev_a_fini_avant_chaque_ecriture_de_table() {
    for champs in [json!({"effacer": true}), json!({"supprimer": ["/dev/sda2", "/dev/sda3"], "zone_mio": 5326})] {
        let mut m = Monde::machine().avec_partitions(false);
        let d = m.disque("/dev/sda");
        m.ecrit(plan(&d, champs.clone()));
        let mut occupe = false;
        for (c, _) in &m.commandes {
            if c[0] == "udevadm" {
                occupe = false;
            }
            if c[0] == "sfdisk" {
                assert!(!occupe, "{champs} {c:?}");
            }
            if c[0] == "sfdisk" || c[0] == "wipefs" {
                occupe = true;
            }
        }
    }
}

#[test]
fn un_disque_de_15_gio_suffit() {
    let mut m = Monde::machine();
    m.blocs[0]["size"] = json!(15 * 1024 * MIO);
    for champs in [json!({"effacer": true}), json!({"zone_mio": 1})] {
        let d = m.disque("/dev/sda");
        let op = m.ecrit(plan(&d, champs));
        assert!(op.racine_debut_mio + op.racine_mio <= 15 * 1024 - 1, "{op:?}");
    }
}

// ----------------------------------------------------- le compte et le système

fn choisi_de(p: &Value) -> Choisi {
    verifier_reglages(p, &HashSet::new(), &|f| f == "Europe/Paris" || f == "America/Montreal").unwrap()
}

fn dossier(nom: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("grenos-essai-{nom}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn les_choix_vont_sur_le_disque_le_mot_de_passe_seulement_par_l_entree() {
    let mut m = Monde::machine();
    m.essai = true; // pas le Wi-Fi de la machine d'essai
    m.reponses = vec![(vec!["blkid".into()], "uuid-1".into()), (vec!["locale".into(), "-a".into()], "fr_FR.utf8".into())];
    let secret = "Essai-pas-un-vrai";
    let d = m.disque("/dev/sda");
    let choisi = choisi_de(&plan(&d, json!({"clavier": {"disposition": "ca", "variante": "eng"}, "fuseau": "America/Montreal",
        "compte": {"login": "camille", "nom": "Camille D", "mot_de_passe": secret}})));
    let cible = dossier("choix");
    configurer(&mut m, &cible, &en_clair(), &choisi).unwrap();
    let mut ecrits = String::new();
    fn tout(d: &Path, t: &mut String) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() { tout(&e.path(), t) } else { t.push_str(&crate::commun::lire(e.path())) }
        }
    }
    tout(&cible, &mut ecrits);
    let arguments: String = m.commandes.iter().map(|(c, _)| c.join(" ")).collect::<Vec<_>>().join(" ");
    assert!(!arguments.contains(secret) && !ecrits.contains(secret), "le mot de passe a fui");
    let definir: Vec<&Option<String>> = m.commandes.iter().filter(|(c, _)| c.contains(&"definir".to_string())).map(|(_, e)| e).collect();
    assert_eq!(definir, [&Some(format!("{secret}\n"))]);
    assert!(arguments.contains("grenos-compte definir camille demander"), "sans choix, la session demande le mot de passe");
    for attendu in ["login=camille", "nom=Camille D", "XKBLAYOUT=\"ca\"", "XKBVARIANT=\"eng\"", "America/Montreal"] {
        assert!(ecrits.contains(attendu), "{attendu}");
    }
    let _ = std::fs::remove_dir_all(cible);
}

fn en_clair() -> Creees {
    Creees { efi: "/dev/sda1".into(), boot: None, racine: "/dev/sda2".into(), coffre: None }
}

// ------------------------------------------------- le disque chiffré (1er janvier)

const PHRASE: &str = "une phrase d'essai";

#[test]
fn chiffre_le_demarrage_reste_a_part_et_la_phrase_ne_fuit_pas() {
    let mut m = Monde::machine();
    let d = m.disque("/dev/sda");
    let op = m.ecrit(plan(&d, json!({"effacer": true, "chiffrement": {"phrase": PHRASE}})));
    // La même place qu'en clair : /boot se prend DANS la taille de grenOS.
    let clair = calculer(&d, &plan(&d, json!({"effacer": true}))).unwrap();
    assert_eq!(op.boot_debut_mio, Some(clair.racine_debut_mio));
    assert_eq!((op.racine_debut_mio, op.racine_mio), (clair.racine_debut_mio + BOOT_MIO, clair.racine_mio - BOOT_MIO));
    assert!(clair.boot_debut_mio.is_none());
    let texte = entree_sfdisk(&m);
    assert!(texte.contains("name=\"grenOS-demarrage\"") && texte.lines().filter(|l| l.starts_with("start=")).count() == 3, "{texte}");
    // La phrase : par l'entrée seulement, deux fois, sans fin de ligne.
    let crypt: Vec<&(Vec<String>, Option<String>)> = m.commandes.iter().filter(|(c, _)| c[0] == "cryptsetup").collect();
    assert_eq!(crypt.iter().map(|(c, _)| c[1].as_str()).collect::<Vec<_>>(), ["luksFormat", "open"]);
    assert!(crypt.iter().all(|(_, e)| e.as_deref() == Some(PHRASE)));
    assert!(!m.commandes.iter().any(|(c, _)| c.join(" ").contains(PHRASE)), "la phrase est dans une commande, donc dans le journal");
    assert!(!serde_json::to_string(&op).unwrap().contains(PHRASE), "l'opération va au journal");
    // Le système se pose DANS le coffre, pas sur la partition.
    let formats: Vec<&String> = m.commandes.iter().filter(|(c, _)| c[0] == "mkfs.ext4").map(|(c, _)| c.last().unwrap()).collect();
    assert_eq!(formats, [&format!("/dev/sda@{}", clair.racine_debut_mio), "/dev/mapper/grenos-racine"]);
}

#[test]
fn la_cle_de_secours_ouvre_sous_ses_deux_formes_et_ne_fuit_pas() {
    let cle = cle_de_secours().unwrap();
    let mut m = Monde::machine();
    let d = m.disque("/dev/sda");
    let p = plan(&d, json!({"effacer": true, "chiffrement": {"phrase": PHRASE, "secours": cle}}));
    assert_eq!(choisi_de(&p).secours.as_deref(), Some(cle.as_str()));
    m.ecrit(p);
    let groupes = secours_en_groupes(&cle);
    assert_eq!(groupes.replace(' ', ""), cle);
    let crypt: Vec<(&str, Option<&str>)> = m.commandes.iter().filter(|(c, _)| c[0] == "cryptsetup").map(|(c, e)| (c[1].as_str(), e.as_deref())).collect();
    let (un, deux) = (format!("{PHRASE}\n{cle}\n"), format!("{PHRASE}\n{groupes}\n"));
    assert_eq!(crypt, [("luksFormat", Some(PHRASE)), ("luksAddKey", Some(un.as_str())), ("open", Some(cle.as_str())),
                       ("luksAddKey", Some(deux.as_str())), ("open", Some(groupes.as_str())), ("open", Some(PHRASE))]);
    for (c, _) in &m.commandes {
        let c = c.join(" ");
        assert!(!c.contains(&cle) && !c.contains(&groupes), "la clé est dans une commande, donc dans le journal");
    }
}

#[test]
fn les_cles_de_secours_se_tapent_partout() {
    let cles: HashSet<String> = (0..200).map(|_| cle_de_secours().unwrap()).collect();
    assert_eq!(cles.len(), 200, "deux clés pareilles");
    assert!(cles.iter().all(|c| secours_valide(c)));
    let vues: HashSet<char> = cles.iter().flat_map(|c| c.chars()).collect();
    assert_eq!(vues.len(), LETTRES_SECOURS.len(), "toutes les lettres servent");
    // a q z w m y changent de place d'un clavier à l'autre ; i l o se lisent mal.
    assert!("aqzwmyilo".chars().all(|c| !vues.contains(&c)));
    for mauvaise in ["", "bcde", "BCDEFGHJKNPRSTUVXBCDEFGH", "bcdefghjknprstuvxbcdefg\n", "bcde fghj knpr stuv xbcd"] {
        assert!(!secours_valide(mauvaise), "{mauvaise:?}");
        let mut m = Monde::machine();
        let d = m.disque("/dev/sda");
        m.refuse(plan(&d, json!({"effacer": true, "chiffrement": {"phrase": PHRASE, "secours": mauvaise}})));
    }
}

#[test]
fn une_phrase_trop_courte_ou_illisible_ne_touche_a_rien() {
    for c in [json!({}), json!({"phrase": "court"}), json!({"phrase": "une\nphrase longue"}), json!({"phrase": 12345678}), json!({"phrase": null}),
              json!(true), json!("une phrase d'essai")] {
        let mut m = Monde::machine();
        let d = m.disque("/dev/sda");
        m.refuse(plan(&d, json!({"effacer": true, "chiffrement": c})));
    }
    // Rien de demandé : rien n'est chiffré.
    for c in [Value::Null, json!(null)] {
        let mut m = Monde::machine();
        let d = m.disque("/dev/sda");
        assert!(m.ecrit(plan(&d, json!({"effacer": true, "chiffrement": c}))).boot_debut_mio.is_none());
    }
}

#[test]
fn chiffre_il_faut_un_gio_de_plus() {
    for (gio, tient) in [(15, false), (16, true)] {
        let mut m = Monde::machine();
        m.blocs[0]["size"] = json!(gio * 1024 * MIO);
        let d = m.disque("/dev/sda");
        let p = plan(&d, json!({"effacer": true, "chiffrement": {"phrase": PHRASE}}));
        if tient {
            let op = m.ecrit(p);
            assert!(op.racine_mio >= MINIMUM_RACINE_MIO && op.racine_debut_mio + op.racine_mio < gio * 1024);
        } else {
            assert!(m.refuse(p).contains("15 Gio pour grenOS chiffré"));
        }
    }
}

#[test]
fn a_cote_de_windows_seule_la_place_de_grenos_est_chiffree() {
    let mut m = Monde::machine().avec_partitions(true);
    let d = m.disque("/dev/sda");
    let op = m.ecrit(plan(&d, json!({"supprimer": ["/dev/sda3"], "zone_mio": 15054, "chiffrement": {"phrase": PHRASE}})));
    assert_eq!((op.efi.as_deref(), op.boot_debut_mio, op.racine_debut_mio), (Some("/dev/sda1"), Some(15054), 15054 + BOOT_MIO));
    for (c, _) in m.commandes.iter().filter(|(c, _)| c[0] == "cryptsetup") {
        assert!(c.iter().filter(|a| a.starts_with("/dev/")).all(|a| *a == format!("/dev/sda@{}", 15054 + BOOT_MIO)), "{c:?}");
    }
}

#[test]
fn le_noyau_sort_du_coffre_apres_la_copie_et_rien_ne_reste_dessous() {
    let cible = dossier("boot");
    std::fs::create_dir_all(cible.join("boot/grub")).unwrap();
    std::fs::write(cible.join("boot/vmlinuz-1"), "noyau").unwrap();
    let mut m = Monde::machine();
    sortir_boot(&mut m, &cible, "/dev/sda2").unwrap();
    let faits: Vec<&str> = m.commandes.iter().map(|(c, _)| c[0].as_str()).collect();
    assert_eq!(faits, ["mount", "cp", "umount"]);
    assert!(m.commandes[1].0.contains(&format!("{}/boot/.", cible.display())), "tout le contenu, pas le dossier");
    assert_eq!(std::fs::read_dir(cible.join("boot")).unwrap().count(), 0, "un point de montage vide");
    // Une copie ratée n'efface pas le seul noyau.
    std::fs::write(cible.join("boot/vmlinuz-1"), "noyau").unwrap();
    m.ratent = vec!["cp".into()];
    assert!(sortir_boot(&mut m, &cible, "/dev/sda2").is_err());
    assert!(cible.join("boot/vmlinuz-1").exists());
    assert_eq!(m.commandes.last().unwrap().0[0], "umount", "et la partition est rendue");
    let _ = std::fs::remove_dir_all(cible);
}

#[test]
fn le_disque_chiffre_sait_redemarrer() {
    let mut m = Monde::machine();
    m.essai = true;
    m.reponses = vec![(vec!["blkid".into()], "uuid-1".into()), (vec!["locale".into(), "-a".into()], "fr_FR.utf8".into())];
    let d = m.disque("/dev/sda");
    let choisi = choisi_de(&plan(&d, json!({"chiffrement": {"phrase": PHRASE}})));
    let lire = |creees: &Creees, m: &mut Monde, nom: &str| {
        let cible = dossier(nom);
        configurer(m, &cible, creees, &choisi).unwrap();
        let l = |f: &str| crate::commun::lire(cible.join(f));
        let vu = (l("etc/fstab"), l("etc/crypttab"), l("etc/initramfs-tools/conf.d/grenos-chiffrement"));
        let _ = std::fs::remove_dir_all(cible);
        vu
    };
    let (fstab, crypttab, initramfs) = lire(&Creees { boot: Some("/dev/sda2".into()), racine: "/dev/mapper/grenos-racine".into(), coffre: Some("/dev/sda3".into()), ..en_clair() }, &mut m, "chiffre");
    assert!(fstab.contains("/dev/mapper/grenos-racine / ext4") && fstab.contains("UUID=uuid-1 /boot ext4") && fstab.contains(" /boot/efi vfat"), "{fstab}");
    assert!(crypttab.contains("grenos-racine UUID=uuid-1 none luks,discard,initramfs,tries=0,keyscript=/usr/lib/grenos/grenos-phrase\n"), "{crypttab}");
    assert!(initramfs.contains("KEYMAP=y"), "la phrase se taperait en QWERTY");
    assert!(!format!("{fstab}{crypttab}{initramfs}").contains(PHRASE));
    let (fstab, crypttab, initramfs) = lire(&en_clair(), &mut m, "clair");
    assert!(fstab.contains("UUID=uuid-1 / ext4") && !fstab.contains(" /boot ext4"), "{fstab}");
    assert!(crypttab.is_empty() && initramfs.is_empty(), "rien ne change pour un disque en clair");
}

#[test]
fn la_session_peut_s_ouvrir_seule_sans_perdre_le_mot_de_passe() {
    let d = Monde::machine().disque("/dev/sda");
    let avec = |auto: Value| choisi_de(&plan(&d, json!({"compte": {"login": "camille", "nom": "C", "mot_de_passe": "un-essai", "ouverture_auto": auto}})));
    assert!(avec(json!(true)).ouverture_auto);
    for non in [json!(false), Value::Null, json!("true"), json!(1)] {
        assert!(!avec(non).ouverture_auto, "seul un vrai « oui » ouvre la session");
    }
    assert_eq!(avec(json!(true)).mot_de_passe, "un-essai");
}

#[test]
fn un_lien_du_disque_installe_ne_fait_jamais_ecrire_sur_le_systeme_qui_tourne() {
    let base = dossier("liens");
    let cible = base.join("a/b/cible");
    std::fs::create_dir_all(cible.join("etc/default")).unwrap();
    std::os::unix::fs::symlink("/etc/locale.conf", cible.join("etc/default/locale")).unwrap();
    std::os::unix::fs::symlink("../../../../dehors", cible.join("etc/hostname")).unwrap();
    assert_eq!(chemin_du_disque(&cible, "etc/default/locale").unwrap(), cible.join("etc/locale.conf"));
    assert_eq!(chemin_du_disque(&cible, "etc/hostname").unwrap(), cible.join("dehors"), "« .. » sort du disque installé");
    std::os::unix::fs::symlink("boucle", cible.join("boucle")).unwrap();
    assert!(chemin_du_disque(&cible, "boucle").is_err());
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn un_nom_que_la_page_accepte_le_moteur_l_accepte() {
    let d = Monde::machine().disque("/dev/sda");
    for nom in ["Jean\u{a0}Paul", "Zoé", "A\u{200d}B"] {
        assert_eq!(choisi_de(&plan(&d, json!({"compte": {"login": "camille", "nom": nom, "mot_de_passe": "un-essai"}}))).nom, nom);
    }
    let p = plan(&d, json!({"compte": {"login": "camille", "nom": "A\u{85}B", "mot_de_passe": "un-essai"}}));
    assert!(verifier_reglages(&p, &HashSet::new(), &|_| true).is_err(), "un signe de contrôle est passé");
}

#[test]
fn chaque_clavier_que_la_page_propose_passe_au_moteur() {
    let d = Monde::machine().disque("/dev/sda");
    let texte = crate::commun::lire(concat!(env!("CARGO_MANIFEST_DIR"), "/../config/includes.chroot/usr/share/grenos/premier.json"));
    let v: Value = serde_json::from_str(&texte).unwrap();
    for c in v["claviers"].as_array().unwrap() {
        let p = plan(&d, json!({"clavier": {"disposition": c["disposition"], "variante": c["variante"]}, "fuseau": c["fuseau"]}));
        verifier_reglages(&p, &HashSet::new(), &|_| true).unwrap_or_else(|e| panic!("{c} : {e}"));
    }
}

#[test]
fn grub_du_disque_grenos_et_l_ecran_de_chargement() {
    let modele = "GRUB_DISTRIBUTOR=`( . /etc/os-release; echo ${NAME:-Debian} ) 2>/dev/null`\n#GRUB_TERMINAL=console\nGRUB_CMDLINE_LINUX_DEFAULT=\"quiet\"\nGRUB_CMDLINE_LINUX=\"\"\n";
    for texte in [modele, ""] {
        let fait = habiller_grub(texte);
        let lignes: Vec<&str> = fait.lines().collect();
        assert_eq!(lignes.iter().filter(|l| **l == "GRUB_DISTRIBUTOR='grenOS'").count(), 1, "{fait}");
        assert_eq!(lignes.iter().filter(|l| **l == "GRUB_CMDLINE_LINUX_DEFAULT=\"quiet splash\"").count(), 1, "{fait}");
        assert_eq!(lignes.iter().filter(|l| l.starts_with("GRUB_CMDLINE_LINUX_DEFAULT=")).count(), 1, "{fait}");
    }
    assert!(habiller_grub(modele).contains("GRUB_CMDLINE_LINUX=\"\""));
}

#[test]
fn le_wifi_reserve_au_compte_de_la_cle_passe_au_nouveau_compte() {
    let avant = "[connection]\nid=maison\npermissions=user:grenos:;\n[wifi]\nssid=maison\n";
    assert_eq!(reseau_pour(avant, "camille"), avant.replace("user:grenos:", "user:camille:"));
    let commun = "[connection]\nid=maison\n";
    assert_eq!(reseau_pour(commun, "camille"), commun);
}

#[test]
fn les_paquets_a_retirer() {
    let t = "backend: apt\noperations:\n  - try_remove:\n    - calamares\n    - live-boot\n    -pas-ca\n    - x\n";
    assert_eq!(a_retirer(t), ["calamares", "live-boot"]);
    assert!(a_retirer("rien").is_empty());
}

#[test]
fn les_numeros_de_partition() {
    assert_eq!(numero("/dev/sda3"), Some(3));
    assert_eq!(numero("/dev/nvme0n1p12"), Some(12));
    assert_eq!(numero("/dev/sda"), None);
}

// --------------------------------------------------------- réduire Windows (9 décembre)

const WINDOWS: &str = "/dev/nvme0n1p3";

fn windows(d: &Disque) -> &Partition {
    d.partitions.iter().find(|p| p.dev == WINDOWS).unwrap()
}

#[test]
fn windows_dit_jusqu_ou_il_se_reduit() {
    let d = Monde::machine().disque("/dev/nvme0n1");
    assert_eq!(windows(&d).reductible_mio, Some(180 * 1024 + MARGE_WINDOWS_MIO));
    let secours = d.partitions.iter().find(|p| p.dev == "/dev/nvme0n1p4").unwrap();
    assert!(secours.reductible_mio.is_none(), "la récupération de Windows ne se réduit pas");
    assert!(d.libres.is_empty(), "le disque de Windows est plein : aucune place sans réduire");
}

#[test]
fn windows_en_veille_prolongee_ne_se_reduit_pas_et_le_dit() {
    let mut m = Monde::machine();
    m.ntfs.insert(WINDOWS.into(), Err(raison_ntfs("The NTFS partition is hibernated. Windows must be resumed and turned off properly")));
    let d = m.disque("/dev/nvme0n1");
    assert!(windows(&d).reductible_mio.is_none());
    assert!(windows(&d).reduction_raison.as_deref().unwrap().contains("Arrêter"));
    let reduire = json!({"reduire": {"dev": WINDOWS, "taille_mio": 400 * 1024}, "zone_mio": 217 + 400 * 1024});
    m.refuse(plan(&d, reduire));
}

#[test]
fn windows_ouvert_dans_fichiers_ne_se_reduit_pas() {
    let mut m = Monde::machine();
    m.blocs[3]["children"][2]["mountpoints"] = json!(["/media/grenos/Windows"]);
    let d = m.disque("/dev/nvme0n1");
    assert!(windows(&d).reduction_raison.as_deref().unwrap().contains("Éjecter"));
}

#[test]
fn windows_trop_plein_ne_se_reduit_pas() {
    let mut m = Monde::machine();
    m.ntfs.insert(WINDOWS.into(), Ok(950 * 1024 * MIO));
    assert!(windows(&m.disque("/dev/nvme0n1")).reductible_mio.is_none());
}

#[test]
fn reduire_windows_puis_installer_dans_la_place_rendue() {
    let mut m = Monde::machine();
    let d = m.disque("/dev/nvme0n1");
    let garde = 400 * 1024;
    let op = m.ecrit(plan(&d, json!({"reduire": {"dev": WINDOWS, "taille_mio": garde}, "zone_mio": 217 + garde})));
    assert_eq!(op.reduire, Some(Reduction { dev: WINDOWS.into(), numero: 3, taille_mio: garde }));
    assert_eq!(op.efi.as_deref(), Some("/dev/nvme0n1p1"), "l'EFI de Windows, sur le même disque, sert");
    assert_eq!(op.racine_debut_mio, 217 + garde);
    assert_eq!(op.racine_mio, 952917 - (217 + garde), "jusqu'à la récupération de Windows");
    let c: Vec<String> = m.commandes.iter().map(|(c, _)| c.join(" ")).collect();
    let octets = (garde * MIO).to_string();
    let essai = c.iter().position(|l| l.starts_with("ntfsresize --no-action") && l.contains(&octets)).expect("essai à blanc");
    let vrai = c.iter().position(|l| l.starts_with("ntfsresize --no-progress-bar") && l.contains(&octets)).expect("réduction");
    let table = c.iter().position(|l| l.starts_with("sfdisk --no-reread -N 3 /dev/nvme0n1")).expect("partition réduite");
    let ajout = c.iter().position(|l| l.starts_with("sfdisk --append")).expect("grenOS créé");
    assert!(essai < vrai && vrai < table && table < ajout, "{c:#?}");
    let (_, oui) = &m.commandes[vrai];
    assert_eq!(oui.as_deref(), Some("y\n"), "ntfsresize demande confirmation");
    assert!(!c.iter().any(|l| l.contains("--force")), "jamais --force : un Windows à vérifier doit être refusé");
    let (_, taille) = &m.commandes[table];
    assert_eq!(taille.as_deref(), Some(format!(",{}\n", garde * MIO / 512).as_str()));
    assert!(!m.commandes.iter().any(|(c, _)| c[0] == "mkfs.vfat" || c[0] == "wipefs"), "rien d'autre n'est effacé");
}

#[test]
fn reduire_windows_en_secteurs_de_4096() {
    let mut m = Monde::machine();
    m.secteur = 4096;
    let d = m.disque("/dev/nvme0n1");
    m.ecrit(plan(&d, json!({"reduire": {"dev": WINDOWS, "taille_mio": 300 * 1024}, "zone_mio": 217 + 300 * 1024})));
    let (_, taille) = m.commandes.iter().find(|(c, _)| c.contains(&"-N".to_string())).unwrap();
    assert_eq!(taille.as_deref(), Some(format!(",{}\n", 300 * 1024 * MIO / 4096).as_str()));
}

#[test]
fn reduire_windows_refuse_ce_qui_ne_va_pas_sans_rien_ecrire() {
    let garde_min = 180 * 1024 + MARGE_WINDOWS_MIO;
    for (reduire, zone) in [
        (json!({"dev": WINDOWS, "taille_mio": garde_min - 1}), 217 + garde_min - 1),   // sous la marge
        (json!({"dev": WINDOWS, "taille_mio": 952700}), 217 + 952700),                  // pas plus petit
        (json!({"dev": WINDOWS, "taille_mio": 945 * 1024}), 217 + 945 * 1024),          // grenOS n'y tient pas
        (json!({"dev": "/dev/nvme0n1p4", "taille_mio": 200}), 952917 + 200),            // la récupération
        (json!({"dev": "/dev/sda1", "taille_mio": 400 * 1024}), 217 + 400 * 1024),      // un autre disque
        (json!({"dev": WINDOWS, "taille_mio": "400"}), 217 + 400 * 1024),               // illisible
        (json!({"dev": WINDOWS, "taille_mio": 400 * 1024}), 1),                         // mauvais espace
    ] {
        let mut m = Monde::machine();
        let d = m.disque("/dev/nvme0n1");
        m.refuse(plan(&d, json!({"reduire": reduire, "zone_mio": zone})));
    }
    // Réduire ET supprimer la même partition ; réduire ET tout effacer.
    let mut m = Monde::machine();
    let d = m.disque("/dev/nvme0n1");
    m.refuse(plan(&d, json!({"reduire": {"dev": WINDOWS, "taille_mio": 400 * 1024}, "supprimer": [WINDOWS], "zone_mio": 217})));
    let mut m = Monde::machine();
    let d = m.disque("/dev/nvme0n1");
    m.refuse(plan(&d, json!({"reduire": {"dev": WINDOWS, "taille_mio": 400 * 1024}, "effacer": true})));
}

#[test]
fn la_reduction_passe_avant_toute_suppression() {
    let mut m = Monde::machine();
    // Une vieille partition Linux après la récupération, à supprimer aussi.
    m.blocs[3]["children"].as_array_mut().unwrap().push(part("/dev/nvme0n1p5", Some("ext4")));
    let mut t = m.tables["/dev/nvme0n1"].clone();
    t["partitions"].as_array_mut().unwrap().push(json!({"node": "/dev/nvme0n1p5", "start": 953861 * MIO / 512, "size": 2048 * MIO / 512, "type": TYPE_LINUX}));
    m.tables.insert("/dev/nvme0n1".into(), t);
    let d = m.disque("/dev/nvme0n1");
    m.ecrit(plan(&d, json!({"reduire": {"dev": WINDOWS, "taille_mio": 400 * 1024}, "supprimer": ["/dev/nvme0n1p5"], "zone_mio": 217 + 400 * 1024})));
    let c: Vec<String> = m.commandes.iter().map(|(c, _)| c.join(" ")).collect();
    let reduit = c.iter().position(|l| l.contains("-N 3")).unwrap();
    let supprime = c.iter().position(|l| l.starts_with("sfdisk --delete")).unwrap();
    assert!(reduit < supprime, "{c:#?}");
}

#[test]
fn ntfsresize_se_lit() {
    let sortie = "Space in use       : 17 MB (0,5%)\nCollecting resizing constraints ...\nYou might resize at 16666624 bytes or 17 MB (freeing 3205 MB).\n";
    assert_eq!(minimum_ntfs(sortie), Some(16666624));
    assert_eq!(minimum_ntfs("ERROR"), None);
    assert!(raison_ntfs("Volume is scheduled for check.\nRun chkdsk /f and").contains("vérifier"));
    assert!(raison_ntfs("Windows is hibernated, refused to mount.").contains("démarrage rapide"));
    assert!(raison_ntfs("rien de connu").contains("Gestion des disques"));
}
