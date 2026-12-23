//! Ce que montre la page « Aperçu » : combien de requêtes ce PC a faites à ses
//! serveurs, lesquelles, la place prise et restante, et le temps allumé.
//!
//! Tout est noté ici, sur le PC qui gère : rien de plus ne tourne sur les
//! serveurs, et un serveur d'une version d'avant compte aussi. La fenêtre, la
//! commande et l'IA écrivent dans le même carnet, parfois en même temps.

use crate::commun::{ecrire, lire};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Le détail des dernières requêtes ; les nombres, eux, comptent tout.
const RECENTES: usize = 300;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Carnet {
    /// Le premier jour compté.
    depuis: u64,
    requetes: u64,
    ia: u64,
    ratees: u64,
    /// Les vérifications que la fenêtre fait toute seule, toutes les quelques
    /// secondes : à part, elles noieraient le reste.
    auto: u64,
    jour: u32,
    du_jour: u64,
    serveurs: BTreeMap<String, Machine>,
    recentes: VecDeque<Requete>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Machine {
    requetes: u64,
    /// Secondes allumé, avant l'allumage en cours.
    avant: u64,
    /// L'allumage en cours, ou le dernier vu : (début, dernière fois vu).
    allumage: (u64, u64),
    premier: u64,
    /// Octets : (utilisés, en tout).
    disque: (u64, u64),
    memoire: (u64, u64),
    conteneur: bool,
}

#[derive(Serialize, Deserialize)]
struct Requete {
    quand: u64,
    id: String,
    nom: String,
    qui: String,
    op: String,
    quoi: String,
    bien: bool,
}

impl Machine {
    /// Un serveur dit depuis combien de temps il est allumé : une seule visite
    /// compte donc aussi les heures où personne ne regardait. S'il a démarré
    /// avant la dernière visite, c'est toujours le même allumage.
    fn vue(&mut self, quand: u64, etat: &Value) {
        let debut = quand.saturating_sub(etat["allume"].as_u64().unwrap_or(0));
        if self.premier == 0 {
            self.premier = debut;
            self.allumage = (debut, quand);
        } else if debut <= self.allumage.1 {
            self.allumage.1 = self.allumage.1.max(quand);
        } else {
            self.avant += self.allumage.1 - self.allumage.0;
            self.allumage = (debut, quand);
        }
        self.disque = etat["disques"].as_array().into_iter().flatten().fold((0, 0), |(u, t), d| (u + d["utilise"].as_u64().unwrap_or(0), t + d["total"].as_u64().unwrap_or(0)));
        self.memoire = (etat["memoire"][0].as_u64().unwrap_or(0), etat["memoire"][1].as_u64().unwrap_or(0));
        self.conteneur = etat["conteneur"] == true;
    }

    fn allume(&self) -> u64 {
        self.avant + (self.allumage.1 - self.allumage.0)
    }
}

impl Carnet {
    fn ajouter(&mut self, jour: u32, r: Requete) {
        self.requetes += 1;
        self.ia += (r.qui == "ia") as u64;
        self.ratees += !r.bien as u64;
        if self.jour != jour {
            (self.jour, self.du_jour) = (jour, 0);
        }
        self.du_jour += 1;
        self.serveurs.entry(r.id.clone()).or_default().requetes += 1;
        self.recentes.push_back(r);
        while self.recentes.len() > RECENTES {
            self.recentes.pop_front();
        }
    }
}

// ---- Qui demande, et quoi ----------------------------------------------------------

static QUI: OnceLock<&str> = OnceLock::new();

/// « fenetre » ou « ia », dit une fois au départ. Sinon, c'est la commande.
pub fn je_suis(qui: &'static str) {
    let _ = QUI.set(qui);
}

fn qui() -> &'static str {
    QUI.get().unwrap_or(&"commande")
}

/// Ce que dit une requête, en une ligne. Rien si elle est automatique.
/// Ce qu'on tape PENDANT une commande (un mot de passe) n'est pas une requête :
/// il ne passe jamais par ici.
pub fn quoi(op: &str, v: &Value) -> Option<String> {
    let t = |k: &str| v[k].as_str().unwrap_or("");
    if (op == "etat" && qui() == "fenetre") || (op == "commun" && t("action") == "etat") {
        return None;
    }
    let m: Vec<&str> = match op {
        "renommer" => vec![t("de"), "→", t("vers")],
        _ => ["texte", "action", "nom", "mot", "chemin"].iter().map(|k| t(k)).filter(|x| !x.is_empty()).collect(),
    };
    Some(m.join(" ").chars().take(300).collect())
}

// ---- Le carnet ---------------------------------------------------------------------

/// Les vérifications automatiques pas encore écrites : une écriture par minute
/// suffit, pas une toutes les cinq secondes.
struct Attente {
    auto: u64,
    vus: BTreeMap<String, (u64, Value)>,
    ecrit: Option<Instant>,
}

static ATTENTE: Mutex<Attente> = Mutex::new(Attente { auto: 0, vus: BTreeMap::new(), ecrit: None });

fn maintenant() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Le jour d'ici, pas celui de Londres : 20261223.
#[cfg(unix)]
fn jour() -> u32 {
    // SAFETY: localtime_r ne remplit que `d`.
    unsafe {
        let t = maintenant() as libc::time_t;
        let mut d: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut d);
        ((d.tm_year + 1900) * 10000 + (d.tm_mon + 1) * 100 + d.tm_mday) as u32
    }
}

#[cfg(windows)]
fn jour() -> u32 {
    // SAFETY: GetLocalTime ne remplit que `d`.
    unsafe {
        let mut d = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut d);
        d.wYear as u32 * 10000 + d.wMonth as u32 * 100 + d.wDay as u32
    }
}

fn relire(d: &Path) -> Carnet {
    serde_json::from_str(&lire(d.join("activite.json"))).unwrap_or_default()
}

/// Relit, change, réécrit, sans qu'un autre programme écrive entre les deux.
fn changer(d: &Path, f: impl FnOnce(&mut Carnet)) -> std::io::Result<()> {
    std::fs::create_dir_all(d)?;
    let verrou = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(d.join("activite.verrou"))?;
    verrou.lock()?;
    let mut c = relire(d);
    if c.depuis == 0 {
        c.depuis = maintenant();
    }
    f(&mut c);
    // Une commande tapée peut contenir un secret : personne d'autre ne lit.
    ecrire(d.join("activite.json"), &serde_json::to_string(&c)?, true)
}

fn ecrire_attente(a: &mut Attente, r: Option<Requete>) {
    let (auto, vus) = (std::mem::take(&mut a.auto), std::mem::take(&mut a.vus));
    a.ecrit = Some(Instant::now());
    // Un carnet qui ne s'écrit pas (disque plein) n'empêche pas de travailler.
    let _ = changer(&crate::gestion::dossier(), |c| {
        c.auto += auto;
        for (id, (quand, etat)) in &vus {
            c.serveurs.entry(id.clone()).or_default().vue(*quand, etat);
        }
        if let Some(r) = r {
            c.ajouter(jour(), r);
        }
    });
}

/// Une requête a eu sa réponse. `quoi` : voir la fonction du même nom.
pub fn noter(s: &crate::gestion::Serveur, op: &str, quoi: Option<String>, bien: bool, etat: Option<&Value>) {
    let mut a = ATTENTE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(e) = etat {
        a.vus.insert(s.id.clone(), (maintenant(), e.clone()));
    }
    match quoi {
        Some(quoi) => ecrire_attente(&mut a, Some(Requete { quand: maintenant(), id: s.id.clone(), nom: s.nom.clone(), qui: qui().into(), op: op.into(), quoi, bien })),
        None => {
            a.auto += 1;
            if a.ecrit.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
                ecrire_attente(&mut a, None);
            }
        }
    }
}

/// Écrit ce qui attend : la fenêtre se ferme, ou la page veut tout savoir.
pub fn garder() {
    let mut a = ATTENTE.lock().unwrap_or_else(|e| e.into_inner());
    if a.auto > 0 || !a.vus.is_empty() {
        ecrire_attente(&mut a, None);
    }
}

/// Oublie le détail des requêtes ; les nombres restent.
pub fn effacer() -> Result<(), String> {
    changer(&crate::gestion::dossier(), |c| c.recentes.clear()).map_err(|e| e.to_string())
}

/// Un serveur retiré de la liste n'a plus de ligne.
pub fn oublier(d: &Path, id: &str) {
    if d.join("activite.json").exists() {
        let _ = changer(d, |c| { c.serveurs.remove(id); });
    }
}

/// Tout ce que la page montre, la requête la plus récente d'abord.
pub fn vue() -> Value {
    garder();
    decrire(&relire(&crate::gestion::dossier()), jour())
}

fn decrire(c: &Carnet, jour: u32) -> Value {
    let serveurs: serde_json::Map<String, Value> = c.serveurs.iter().map(|(id, m)| (id.clone(), json!({
        "requetes": m.requetes, "allume": m.allume(), "premier": m.premier, "vu": m.allumage.1, "disque": m.disque, "memoire": m.memoire, "conteneur": m.conteneur,
    }))).collect();
    json!({
        "depuis": if c.depuis == 0 { maintenant() } else { c.depuis }, "requetes": c.requetes, "ia": c.ia, "ratees": c.ratees, "auto": c.auto,
        "aujourdhui": if c.jour == jour { c.du_jour } else { 0 }, "serveurs": serveurs, "recentes": c.recentes.iter().rev().collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod essais {
    use super::*;

    fn requete(id: &str, qui: &str, bien: bool) -> Requete {
        Requete { quand: 1, id: id.into(), nom: "nas".into(), qui: qui.into(), op: "commande".into(), quoi: "uptime".into(), bien }
    }

    #[test]
    fn le_temps_allume() {
        let mut m = Machine::default();
        let e = |allume: u64| json!({"allume": allume, "disques": [{"utilise": 30, "total": 100}, {"utilise": 5, "total": 50}], "memoire": [2, 8]});
        // Vu pour la première fois, allumé depuis une heure : elle compte.
        m.vue(100_000, &e(3600));
        assert_eq!((m.allume(), m.premier, m.disque, m.memoire), (3600, 96_400, (35, 150), (2, 8)));
        // Le même allumage, revu deux heures après sans que rien n'ait regardé.
        m.vue(107_200, &e(10_800));
        assert_eq!(m.allume(), 10_800);
        // Une seconde de décalage n'invente pas un redémarrage.
        m.vue(107_205, &e(10_804));
        assert_eq!(m.allume(), 10_805);
        // Éteint, puis rallumé depuis dix minutes : la nuit ne compte pas.
        m.vue(150_000, &e(600));
        assert_eq!(m.allume(), 11_405);
        assert_eq!(m.premier, 96_400);
    }

    #[test]
    fn les_nombres() {
        let mut c = Carnet::default();
        for i in 0..RECENTES + 10 {
            c.ajouter(20261223, requete("s1", if i % 2 == 0 { "ia" } else { "fenetre" }, i != 3));
        }
        c.ajouter(20261224, requete("s2", "commande", true));
        let v = decrire(&c, 20261224);
        assert_eq!((v["requetes"].as_u64(), v["ia"].as_u64(), v["ratees"].as_u64(), v["aujourdhui"].as_u64()), (Some(311), Some(155), Some(1), Some(1)));
        assert_eq!((v["serveurs"]["s1"]["requetes"].as_u64(), v["serveurs"]["s2"]["requetes"].as_u64()), (Some(310), Some(1)));
        assert_eq!((v["recentes"].as_array().unwrap().len(), v["recentes"][0]["id"].as_str()), (RECENTES, Some("s2")));
        assert_eq!(decrire(&c, 20261225)["aujourdhui"], 0);
    }

    #[test]
    fn ce_que_dit_une_requete() {
        assert_eq!(quoi("commande", &json!({"texte": "uptime", "dossier": "/root"})).as_deref(), Some("uptime"));
        assert_eq!(quoi("service", &json!({"nom": "nginx", "action": "relancer"})).as_deref(), Some("relancer nginx"));
        assert_eq!(quoi("renommer", &json!({"de": "a", "vers": "b"})).as_deref(), Some("a → b"));
        assert_eq!(quoi("services", &json!({})).as_deref(), Some(""));
        assert_eq!(quoi("commun", &json!({"action": "etat"})), None);
        assert_eq!(quoi("commande", &json!({"texte": "é".repeat(999)})).unwrap().chars().count(), 300);
    }

    #[test]
    fn plusieurs_a_la_fois_ne_perdent_rien() {
        let d = std::env::temp_dir().join(format!("grenserveurs-activite-{}", std::process::id()));
        std::thread::scope(|t| {
            for _ in 0..8 {
                // Un verrou par ouverture du fichier : comme huit programmes.
                t.spawn(|| (0..10).for_each(|_| changer(&d, |c| c.ajouter(1, requete("s1", "ia", true))).unwrap()));
            }
        });
        assert_eq!(relire(&d).requetes, 80);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(d.join("activite.json")).unwrap().permissions()) & 0o777, 0o600);
        oublier(&d, "s1");
        assert!(relire(&d).serveurs.is_empty() && relire(&d).requetes == 80);
        let _ = std::fs::remove_dir_all(d);
    }
}
