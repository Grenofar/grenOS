//! Ce que GrenLink retient : les téléphones appairés, le code d'appairage du
//! moment et les interrupteurs de la fenêtre. Tout est dans
//! ~/.config/grenos/grenlink/, lisible par la personne seule (0600).

use crate::commun::{ecrire_dun_coup as ecrire, lire, maison};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Un téléphone appairé : son empreinte, son nom, et le jeton qu'il présente.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Telephone {
    pub empreinte: String,
    pub nom: String,
    pub jeton: String,
    #[serde(default)]
    pub depuis: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Reglages {
    /// GrenLink écoute-t-il le réseau ? Éteint tant que la personne ne l'a pas
    /// allumé (1er janvier 2027). Absent : voir `est_actif`.
    #[serde(default)]
    pub actif: Option<bool>,
    /// Le réveil par le réseau (Wake-on-LAN). Désactivé par défaut.
    #[serde(default)]
    pub reveil: bool,
    /// Accepter les fichiers d'appareils non appairés (LocalSend…).
    #[serde(default)]
    pub tous: bool,
    /// Claude Code depuis le téléphone. Désactivé par défaut.
    #[serde(default)]
    pub claude: bool,
    /// plan, acceptEdits ou bypassPermissions.
    #[serde(default = "mode_par_defaut")]
    pub claude_mode: String,
    #[serde(default)]
    pub telephones: Vec<Telephone>,
}

fn mode_par_defaut() -> String {
    "acceptEdits".into()
}

impl Default for Reglages {
    fn default() -> Self {
        Reglages { actif: None, reveil: false, tous: false, claude: false, claude_mode: mode_par_defaut(), telephones: Vec::new() }
    }
}

impl Reglages {
    /// Qui s'en sert déjà le garde : un téléphone appairé, ou « Recevoir de
    /// tous » coché, veut dire que la personne a ouvert GrenLink et l'a voulu.
    /// Partout ailleurs, aucun port ne s'ouvre.
    pub fn est_actif(&self) -> bool {
        self.actif.unwrap_or(self.tous || !self.telephones.is_empty())
    }
}

pub const MODES: &[&str] = &["plan", "acceptEdits", "bypassPermissions"];

pub fn dossier() -> PathBuf {
    if let Some(d) = std::env::var_os("GRENOS_GRENLINK_DOSSIER") {
        return PathBuf::from(d);
    }
    maison().join(".config/grenos/grenlink")
}

pub fn maintenant() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn lire_reglages() -> Reglages {
    serde_json::from_str(&lire(dossier().join("reglages.json"))).unwrap_or_default()
}

pub fn ecrire_reglages(r: &Reglages) -> std::io::Result<()> {
    let texte = serde_json::to_string_pretty(r).unwrap_or_default();
    ecrire(dossier().join("reglages.json"), &texte, 0o600)
}

/// Du hasard du système, en hexadécimal.
pub fn hasard_hex(octets: usize) -> String {
    let mut v = vec![0u8; octets];
    getrandom::getrandom(&mut v).expect("hasard du système");
    v.iter().map(|o| format!("{o:02x}")).collect()
}

/// Le code à six chiffres que la fenêtre affiche et que l'on tape sur le
/// téléphone. Valable cinq minutes, cinq essais.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Code {
    pub code: String,
    pub expire: u64,
    #[serde(default)]
    pub essais: u32,
}

pub const DUREE_CODE: u64 = 300;
pub const ESSAIS_MAX: u32 = 5;

fn chemin_code() -> PathBuf {
    dossier().join("code.json")
}

pub fn nouveau_code() -> Code {
    let mut v = [0u8; 4];
    getrandom::getrandom(&mut v).expect("hasard du système");
    let n = u32::from_le_bytes(v) % 1_000_000;
    let code = Code { code: format!("{n:06}"), expire: maintenant() + DUREE_CODE, essais: 0 };
    let _ = ecrire(chemin_code(), &serde_json::to_string(&code).unwrap_or_default(), 0o600);
    code
}

/// Le code en cours, s'il vaut encore.
pub fn code_valide() -> Option<Code> {
    let c: Code = serde_json::from_str(&lire(chemin_code())).ok()?;
    (c.expire > maintenant() && c.essais < ESSAIS_MAX).then_some(c)
}

pub fn effacer_code() {
    let _ = std::fs::remove_file(chemin_code());
}

/// UN ESSAI À LA FOIS (23 décembre). Chaque demande a son fil : cent demandes
/// envoyées ensemble lisaient toutes « 0 essai », comparaient, puis écrivaient
/// toutes « 1 ». Les cinq essais en valaient alors des centaines, assez pour
/// deviner un code à six chiffres depuis le même réseau.
static ESSAI: Mutex<()> = Mutex::new(());

/// Compare le code tapé ; un mauvais essai est compté.
pub fn verifier_code(propose: &str) -> bool {
    essayer(propose) == Some(true)
}

/// None : plus d'essai permis, le code n'a même pas été comparé.
fn essayer(propose: &str) -> Option<bool> {
    let _un_seul = ESSAI.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = code_valide()?;
    if egal_temps_constant(c.code.as_bytes(), propose.trim().as_bytes()) {
        effacer_code();
        return Some(true);
    }
    c.essais += 1;
    // Un essai qu'on ne peut pas compter (disque plein) ne se rejoue pas.
    if ecrire(chemin_code(), &serde_json::to_string(&c).unwrap_or_default(), 0o600).is_err() {
        effacer_code();
    }
    Some(false)
}

pub fn egal_temps_constant(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Ajoute (ou renouvelle) un téléphone ; renvoie son nouveau jeton.
pub fn appairer(empreinte: &str, nom: &str) -> String {
    let mut r = lire_reglages();
    let jeton = hasard_hex(32);
    r.telephones.retain(|t| t.empreinte != empreinte);
    r.telephones.push(Telephone {
        empreinte: empreinte.to_string(),
        nom: nom.chars().filter(|c| !c.is_control()).take(60).collect(),
        jeton: jeton.clone(),
        depuis: maintenant(),
    });
    let _ = ecrire_reglages(&r);
    jeton
}

/// Le téléphone qui présente ce jeton, s'il est appairé.
pub fn telephone_du_jeton(r: &Reglages, jeton: &str) -> Option<Telephone> {
    r.telephones.iter().find(|t| egal_temps_constant(t.jeton.as_bytes(), jeton.as_bytes())).cloned()
}

#[cfg(test)]
mod essais {
    use super::*;

    fn dossier_essai(nom: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("grenlink-essai-{nom}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn appairage_par_code() {
        let d = dossier_essai("code");
        std::env::set_var("GRENOS_GRENLINK_DOSSIER", &d);
        let c = nouveau_code();
        assert_eq!(c.code.len(), 6);
        assert!(!verifier_code("abcdef"));
        assert!(verifier_code(&c.code));
        // Un code ne sert qu'une fois.
        assert!(!verifier_code(&c.code));
        let jeton = appairer("emp", "Loutre Calme");
        let r = lire_reglages();
        assert_eq!(telephone_du_jeton(&r, &jeton).unwrap().nom, "Loutre Calme");
        assert!(telephone_du_jeton(&r, "faux").is_none());
        assert!(!r.claude && !r.reveil, "tout est désactivé par défaut");
        assert!(!Reglages::default().est_actif(), "rien n'écoute avant qu'on l'allume");
        assert!(r.est_actif(), "un téléphone déjà appairé continue de marcher");
        assert!(!Reglages { actif: Some(false), ..r.clone() }.est_actif(), "éteint, même avec un téléphone");
        assert!(Reglages { actif: Some(true), ..Reglages::default() }.est_actif());
        // Un fichier de réglages d'avant, sans ce champ.
        let avant: Reglages = serde_json::from_str(r#"{"tous":true,"telephones":[]}"#).unwrap();
        assert!(avant.est_actif());
        assert!(!serde_json::from_str::<Reglages>("{}").unwrap().est_actif());
        // Cinq mauvais essais : le code ne vaut plus.
        let c = nouveau_code();
        for _ in 0..ESSAIS_MAX {
            verifier_code("000000x");
        }
        assert!(!verifier_code(&c.code));
        // Deux cents essais EN MÊME TEMPS : cinq sont comparés, pas un de plus.
        nouveau_code();
        let depart = std::sync::Arc::new(std::sync::Barrier::new(200));
        let fils: Vec<_> = (0..200).map(|_| {
            let depart = depart.clone();
            std::thread::spawn(move || {
                depart.wait();
                essayer("000000x").is_some()
            })
        }).collect();
        let compares = fils.into_iter().filter_map(|f| f.join().ok()).filter(|c| *c).count();
        assert_eq!(compares, ESSAIS_MAX as usize);
        let _ = std::fs::remove_dir_all(&d);
    }
}
