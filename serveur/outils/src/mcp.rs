//! `grenserveur mcp` : une IA (Claude, ou une autre) voit et commande tous les
//! serveurs reliés à ce PC.
//!
//! MCP, c'est du JSON sur l'entrée et la sortie : l'IA lance ce programme et lui
//! parle. Aucun port ouvert, aucune clé à copier, rien à installer sur les
//! serveurs : elle passe par les mêmes connexions que la fenêtre, avec les
//! mêmes droits que la personne.
//!
//! La personne garde la main dans GrenServeurs, page « IA » : tout permettre,
//! regarder seulement, ou couper. C'est relu à CHAQUE demande. Et tout ce que
//! l'IA fait est noté, et s'y lit.

use crate::commun::{ecrire, lire};
use crate::gestion::{self, Liens};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static LIENS: LazyLock<Liens> = LazyLock::new(Liens::default);
/// Au-delà, on garde le début et la fin : une IA n'a que faire de dix mégaoctets.
const TEXTE_MAX: usize = 60_000;
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

// ---- Ce que la personne permet ----------------------------------------------------

fn reglage() -> PathBuf {
    gestion::dossier().join("ia")
}

fn carnet() -> PathBuf {
    gestion::dossier().join("ia.journal")
}

/// « tout », « lecture » ou « rien ». Coller le JSON dans son IA, c'est déjà
/// dire oui : « tout » tant qu'on n'a rien choisi.
pub fn permis() -> String {
    let p = lire(reglage()).trim().to_string();
    if ["lecture", "rien"].contains(&p.as_str()) { p } else { "tout".into() }
}

pub fn permettre(p: &str) -> Result<(), String> {
    if !["tout", "lecture", "rien"].contains(&p) {
        return Err("réglage inconnu".into());
    }
    ecrire(reglage(), p, false).map_err(|e| e.to_string())
}

fn noter(outil: &str, args: &Value, bien: bool) {
    let quand = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let serveur = args["serveur"].as_str().unwrap_or("");
    let quoi: String = ["commande", "nom", "chemin", "de", "code", "action"].iter().filter(|k| **k != "code").filter_map(|k| args[*k].as_str()).collect::<Vec<_>>().join(" ").chars().take(300).collect();
    let l = json!({"quand": quand, "outil": outil, "serveur": serveur, "quoi": quoi, "bien": bien}).to_string();
    // Les 400 dernières lignes : un carnet, pas des archives.
    let avant = lire(carnet());
    let garde: Vec<&str> = avant.lines().rev().take(399).collect::<Vec<_>>().into_iter().rev().collect();
    let _ = ecrire(carnet(), &format!("{}{}{l}\n", garde.join("\n"), if garde.is_empty() { "" } else { "\n" }), true);
}

/// Ce que l'IA a fait, le plus récent d'abord.
pub fn journal() -> Vec<Value> {
    lire(carnet()).lines().rev().filter_map(|l| serde_json::from_str(l).ok()).take(100).collect()
}

// ---- Les outils --------------------------------------------------------------------

struct Outil {
    nom: &'static str,
    texte: &'static str,
    /// (nom, genre, ce que c'est, obligatoire)
    args: &'static [(&'static str, &'static str, &'static str, bool)],
    lit: bool,
    detruit: bool,
}

const SERVEUR: (&str, &str, &str, bool) = ("serveur", "string", "Le nom du serveur, tel que donné par « serveurs »", true);

const OUTILS: &[Outil] = &[
    Outil { nom: "serveurs", texte: "Liste tous les serveurs reliés à ce PC, avec leur état : en ligne ou non, système, processeur, mémoire, disque, mises à jour en attente. À appeler en premier.", args: &[], lit: true, detruit: false },
    Outil { nom: "etat", texte: "L'état détaillé d'un serveur : matériel, charge, disques, réseau, température, programmes les plus gourmands, version, redémarrage nécessaire.", args: &[SERVEUR], lit: true, detruit: false },
    Outil { nom: "commande", texte: "Exécute une commande shell sur un serveur, en administrateur (bash sous Linux, PowerShell sous Windows), et rend sa sortie, son code et le dossier où elle s'est terminée. « serveur » = « tous » pour la lancer partout en même temps. Rien ne peut répondre à une question : utiliser des options non interactives (-y). « sudo » est inutile. Si un programme demande un mot de passe, ne le demande JAMAIS à la personne : dis-lui quelle commande lancer elle-même dans la page « Commandes » de GrenServeurs, où ce qu'elle tape reste caché.",
        args: &[SERVEUR, ("commande", "string", "La commande", true), ("dossier", "string", "Où la lancer (le dossier personnel, sinon)", false), ("delai", "integer", "Secondes avant de l'arrêter (120 si absent, 3600 au plus)", false)], lit: false, detruit: true },
    Outil { nom: "services", texte: "Les services d'un serveur : en marche, en panne, lancés au démarrage.", args: &[SERVEUR, ("tous", "boolean", "Montrer aussi ceux du système", false)], lit: true, detruit: false },
    Outil { nom: "service", texte: "Agit sur un service.", args: &[SERVEUR, ("nom", "string", "Le service", true), ("action", "string", "lancer, arreter, relancer, auto (au démarrage) ou manuel", true)], lit: false, detruit: true },
    Outil { nom: "journal", texte: "Les 200 dernières lignes du journal d'un service, ou de toute la machine si « nom » est absent.", args: &[SERVEUR, ("nom", "string", "Le service", false)], lit: true, detruit: false },
    Outil { nom: "applications", texte: "Les applications que GrenServeurs propose pour ce serveur, et lesquelles sont installées. Avec « chercher », cherche aussi dans tout Debian.", args: &[SERVEUR, ("chercher", "string", "Un mot", false)], lit: true, detruit: false },
    Outil { nom: "application", texte: "Installe ou enlève une application (nom du catalogue ou paquet Debian), ou s'occupe des mises à jour du serveur.", args: &[SERVEUR, ("action", "string", "installer, enlever, maj (tout mettre à jour) ou verifier (chercher les mises à jour)", true), ("nom", "string", "L'application, pour installer et enlever", false)], lit: false, detruit: true },
    Outil { nom: "fichiers", texte: "Le contenu d'un dossier du stockage d'un serveur (/srv/stockage). Pour le reste de la machine, utiliser « commande ».", args: &[SERVEUR, ("chemin", "string", "Le dossier dans le stockage ; vide pour la racine", false)], lit: true, detruit: false },
    Outil { nom: "commun", texte: "Le stockage commun : un seul stockage que plusieurs serveurs se partagent (Garage). Son état, ses serveurs, ses adresses S3. Avec « chemin », dit sur quels serveurs sont les morceaux de ce fichier. Pour ses fichiers, utiliser fichiers, envoyer, prendre et ranger avec serveur = « commun ».", args: &[("chemin", "string", "Un fichier du stockage commun", false)], lit: true, detruit: false },
    Outil { nom: "envoyer", texte: "Copie un fichier de ce PC vers le stockage d'un serveur.", args: &[SERVEUR, ("fichier", "string", "Le chemin complet sur ce PC", true), ("chemin", "string", "Où le ranger dans le stockage (dossier/nom) ; son nom, sinon", false)], lit: false, detruit: true },
    Outil { nom: "prendre", texte: "Copie un fichier du stockage d'un serveur vers ce PC. N'écrase rien. Rend son chemin.", args: &[SERVEUR, ("chemin", "string", "Le fichier dans le stockage", true), ("dossier", "string", "Le dossier de ce PC (Téléchargements, sinon)", false)], lit: false, detruit: false },
    Outil { nom: "ranger", texte: "Dans le stockage d'un serveur : crée un dossier, renomme ou déplace, ou efface (sans corbeille).", args: &[SERVEUR, ("action", "string", "creer, renommer ou effacer", true), ("chemin", "string", "Le dossier ou le fichier", true), ("vers", "string", "Le nouveau chemin, pour renommer", false)], lit: false, detruit: true },
    Outil { nom: "alimentation", texte: "Redémarre ou éteint un serveur. Éteint, il ne se rallume qu'à la main.", args: &[SERVEUR, ("action", "string", "redemarrer ou eteindre", true)], lit: false, detruit: true },
    Outil { nom: "relier", texte: "Relie un nouveau serveur. Il doit afficher un code (« gren relier » sur grenOS Serveur, ou GrenServeurs, « C'est un serveur »). Il est cherché sur ce réseau et sur celui de la box.", args: &[("code", "string", "Les huit signes, comme K7Q2-M9XA", true), ("adresse", "string", "Son adresse, s'il n'est pas trouvé", false)], lit: false, detruit: false },
    Outil { nom: "fiche", texte: "Change la fiche d'un serveur dans GrenServeurs : le renomme, le retrouve quand son adresse a changé, ou le retire de la liste (le serveur, lui, ne change pas).", args: &[SERVEUR, ("action", "string", "renommer, retrouver ou retirer", true), ("nom", "string", "Le nouveau nom", false)], lit: false, detruit: true },
];

fn fiche_outil(o: &Outil) -> Value {
    let props: serde_json::Map<String, Value> = o.args.iter().map(|(n, g, d, _)| (n.to_string(), json!({"type": g, "description": d}))).collect();
    json!({
        "name": o.nom, "description": o.texte,
        "inputSchema": {"type": "object", "properties": props, "required": o.args.iter().filter(|a| a.3).map(|a| a.0).collect::<Vec<_>>()},
        "annotations": {"readOnlyHint": o.lit, "destructiveHint": o.detruit, "openWorldHint": false},
    })
}

/// Le début et la fin d'un texte trop long, et ce qui manque.
fn couper(t: &str) -> String {
    // Les couleurs d'un terminal n'apprennent rien à une IA.
    let mut propre = String::with_capacity(t.len());
    let mut c = t.chars().peekable();
    while let Some(x) = c.next() {
        if x == '\u{1b}' {
            if c.peek() == Some(&'[') {
                c.next();
                while c.next().is_some_and(|y| !('@'..='~').contains(&y)) {}
            }
        } else if x != '\r' {
            propre.push(x);
        }
    }
    let n = propre.chars().count();
    if n <= TEXTE_MAX {
        return propre;
    }
    let debut: String = propre.chars().take(TEXTE_MAX / 3).collect();
    let fin: String = propre.chars().skip(n - TEXTE_MAX * 2 / 3).collect();
    format!("{debut}\n\n[… {} signes sautés …]\n\n{fin}", n - TEXTE_MAX)
}

/// Une opération qui parle en route. Rend (sortie, code, dossier).
fn suivre(id: &str, op: &str, args: Value, delai: Duration, avance: &dyn Fn(&str)) -> Result<(String, i32, Option<String>), String> {
    let l = LIENS.vers(id)?;
    let sortie = Mutex::new(String::new());
    let fini = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let trop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    use std::sync::atomic::Ordering::SeqCst;
    let r = l.suivre(op, args, |numero| {
        let (l, fini, trop) = (l.clone(), fini.clone(), trop.clone());
        std::thread::spawn(move || {
            let debut = Instant::now();
            while !fini.load(SeqCst) {
                if debut.elapsed() > delai {
                    trop.store(true, SeqCst);
                    l.signaler("arreter", json!({"cible": numero}));
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        });
    }, |t| {
        sortie.lock().unwrap_or_else(|e| e.into_inner()).push_str(t);
        if let Some(l) = t.lines().rfind(|l| !l.trim().is_empty()) {
            avance(l);
        }
    });
    fini.store(true, SeqCst);
    let mut texte = sortie.into_inner().unwrap_or_else(|e| e.into_inner());
    if trop.load(SeqCst) {
        texte += &format!("\n[arrêtée après {} s]", delai.as_secs());
    }
    r.map(|(code, dossier)| (texte, code, dossier))
}

fn rendu(texte: &str, code: i32, dossier: Option<String>) -> String {
    let t = couper(texte);
    let t = t.trim_end();
    format!("{}\n\n[code {code}{}]", if t.is_empty() { "(aucune sortie)" } else { t }, dossier.map(|d| format!(", dans {d}")).unwrap_or_default())
}

fn telechargements() -> PathBuf {
    let maison = crate::commun::maison();
    let dit = lire(maison.join(".config/user-dirs.dirs")).lines().find_map(|l| l.strip_prefix("XDG_DOWNLOAD_DIR=")).map(|x| x.trim_matches('"').replace("$HOME", &maison.to_string_lossy()));
    dit.map(PathBuf::from).unwrap_or_else(|| maison.join("Downloads"))
}

fn executer(nom: &str, a: &Value, avance: &dyn Fn(&str)) -> Result<String, String> {
    let t = |k: &str| a[k].as_str().unwrap_or("").trim();
    let beau = |v: Value| serde_json::to_string_pretty(&v).unwrap_or_default();
    let qui = || gestion::trouver(t("serveur"));
    let demander = |op: &str, v: Value| qui().and_then(|s| LIENS.vers(&s.id)?.demander(op, v));
    // Pour les fichiers, « commun » est le stockage que plusieurs serveurs se
    // partagent : on passe par l'un d'eux.
    let commun = t("serveur") == "commun";
    let fichiers = || if commun { crate::reunion::porte(&LIENS) } else { qui() };
    let ranger = |op: &str, mut v: Value| {
        v["commun"] = json!(commun);
        fichiers().and_then(|s| LIENS.vers(&s.id)?.demander(op, v))
    };
    match nom {
        "serveurs" => {
            // Tous en même temps : un serveur éteint ne fait pas attendre les autres.
            let v: Vec<Value> = std::thread::scope(|p| {
                let fils: Vec<_> = gestion::liste().into_iter().map(|s| p.spawn(move || {
                    let e = LIENS.vers(&s.id).and_then(|l| l.demander("etat", json!({})));
                    let base = json!({"nom": s.nom, "adresse": s.adresse, "systeme": s.systeme});
                    match e {
                        Ok(e) => json!({"nom": s.nom, "adresse": s.adresse, "en_ligne": true, "systeme": e["systeme"], "processeur_pourcent": (e["cpu"].as_f64().unwrap_or(0.0) * 100.0).round(),
                            "memoire_octets": e["memoire"], "disques": e["disques"], "mises_a_jour": e["maj"], "a_redemarrer": e["redemarrer"], "allume_secondes": e["allume"]}),
                        Err(x) => { let mut b = base; b["en_ligne"] = json!(false); b["pourquoi"] = json!(x); b }
                    }
                })).collect();
                fils.into_iter().filter_map(|f| f.join().ok()).collect()
            });
            Ok(if v.is_empty() { "Aucun serveur n'est encore relié à ce PC. L'outil « relier » en ajoute un, avec le code qu'il affiche.".into() } else { beau(json!(v)) })
        }
        "etat" => demander("etat", json!({})).map(beau),
        "commande" => {
            let delai = Duration::from_secs(a["delai"].as_u64().unwrap_or(120).clamp(1, 3600));
            let args = json!({"texte": a["commande"].as_str().unwrap_or(""), "dossier": t("dossier")});
            if !["tous", "all", "*"].contains(&t("serveur")) {
                return suivre(&qui()?.id, "commande", args, delai, avance).map(|(s, c, d)| rendu(&s, c, d));
            }
            let v: Vec<String> = std::thread::scope(|p| {
                let fils: Vec<_> = gestion::liste().into_iter().map(|s| {
                    let args = args.clone();
                    p.spawn(move || format!("## {}\n{}", s.nom, suivre(&s.id, "commande", args, delai, &|_| {}).map(|(t, c, d)| rendu(&t, c, d)).unwrap_or_else(|e| format!("[pas lancée : {e}]"))))
                }).collect();
                fils.into_iter().filter_map(|f| f.join().ok()).collect()
            });
            Ok(couper(&v.join("\n\n")))
        }
        "services" => demander("services", json!({})).map(|v| {
            let tous = a["tous"] == true;
            beau(Value::Array(v.as_array().into_iter().flatten().filter(|s| tous || s["systeme"] != true || s["panne"] == true).cloned().collect()))
        }),
        "service" => demander("service", json!({"nom": t("nom"), "action": t("action")})).map(|_| "Fait.".into()),
        "journal" => demander("journal", json!({"nom": t("nom")})).map(|v| couper(v.as_str().unwrap_or(""))),
        "applications" if !t("chercher").is_empty() => demander("chercher", json!({"mot": t("chercher")})).map(beau),
        "applications" => demander("applis", json!({})).map(beau),
        "application" => {
            if ["installer", "enlever"].contains(&t("action")) && t("nom").is_empty() {
                return Err("Il faut le nom de l'application.".into());
            }
            suivre(&qui()?.id, "appli", json!({"action": t("action"), "nom": t("nom")}), Duration::from_secs(3600), avance).map(|(s, c, _)| rendu(&s, c, None))
        }
        "fichiers" => ranger("stockage", json!({"chemin": t("chemin")})).map(beau),
        "commun" if !t("chemin").is_empty() => crate::reunion::ou(&LIENS, t("chemin")).map(beau),
        "commun" => Ok(match crate::reunion::vue(&LIENS) {
            v if v["commun"].is_null() => "Il n'y a pas encore de stockage commun. La personne en crée un dans GrenServeurs, page « Stockage commun ».".into(),
            v => beau(v["commun"].clone()),
        }),
        "envoyer" => {
            let f = PathBuf::from(t("fichier"));
            let nom = f.file_name().map(|n| n.to_string_lossy().into_owned()).ok_or("Il faut le chemin complet d'un fichier de ce PC.")?;
            if !f.is_file() {
                return Err(format!("Ce fichier n'existe pas sur ce PC : {}", f.display()));
            }
            let vers = if t("chemin").is_empty() { nom } else { t("chemin").to_string() };
            gestion::deposer(&fichiers()?, &f, &vers, commun, &mut |_| {}).map(|_| format!("Rangé dans le stockage : {vers}"))
        }
        "prendre" => {
            let d = if t("dossier").is_empty() { telechargements() } else { PathBuf::from(t("dossier")) };
            gestion::prendre(&fichiers()?, t("chemin"), &d, commun, &mut |_| {}).map(|p| format!("Copié sur ce PC : {}", p.display()))
        }
        "ranger" => match t("action") {
            "creer" => ranger("creer", json!({"chemin": t("chemin")})),
            "effacer" => ranger("effacer", json!({"chemin": t("chemin")})),
            "renommer" => ranger("renommer", json!({"de": t("chemin"), "vers": t("vers")})),
            _ => Err("L'action est creer, renommer ou effacer.".into()),
        }.map(|_| "Fait.".into()),
        "alimentation" => demander("alimentation", json!({"action": t("action")})).map(|_| "C'est parti.".into()),
        "relier" => gestion::ajouter_par_code(t("code"), Some(t("adresse")).filter(|x| !x.is_empty()), None).map(|s| {
            LIENS.fermer(&s.id);
            format!("Relié : « {} », à l'adresse {}.", s.nom, s.adresse)
        }),
        "fiche" => {
            let s = qui()?;
            match t("action") {
                "renommer" => gestion::modifier(&s.id, Some(t("nom")), None, None).map(|s| format!("Il s'appelle maintenant « {} ».", s.nom)),
                "retrouver" => gestion::retrouver(&s.id).map(|s| format!("Retrouvé, à l'adresse {}.", s.adresse)),
                "retirer" => {
                    LIENS.fermer(&s.id);
                    gestion::retirer(&s.id).map(|_| "Retiré de la liste.".into())
                }
                _ => Err("L'action est renommer, retrouver ou retirer.".into()),
            }
        }
        _ => Err("Cet outil n'existe pas.".into()),
    }
}

fn appeler(p: &Value, avance: &dyn Fn(&str)) -> Value {
    let dit = |t: String, mal: bool| json!({"content": [{"type": "text", "text": t}], "isError": mal});
    let nom = p["name"].as_str().unwrap_or("");
    let Some(o) = OUTILS.iter().find(|o| o.nom == nom) else { return dit("Cet outil n'existe pas.".into(), true) };
    let vide = json!({});
    let args = if p["arguments"].is_object() { &p["arguments"] } else { &vide };
    match permis().as_str() {
        "rien" => return dit("La personne a coupé l'accès de l'IA à ses serveurs, dans GrenServeurs, page « IA ». Il faut le lui demander.".into(), true),
        "lecture" if !o.lit => return dit("La personne ne permet que de regarder. Pour agir, il faut le lui demander : GrenServeurs, page « IA », « Tout faire ».".into(), true),
        _ => {}
    }
    if let Some(m) = o.args.iter().find(|x| x.3 && args[x.0].as_str().is_none_or(|v| v.trim().is_empty())) {
        return dit(format!("Il manque « {} » : {}.", m.0, m.2), true);
    }
    let r = executer(nom, args, avance);
    noter(nom, args, r.is_ok());
    match r {
        Ok(t) => dit(t, false),
        Err(e) => dit(e, true),
    }
}

// ---- Le protocole -------------------------------------------------------------------

/// La réponse à un message, ou rien (une notification n'en attend pas).
fn repondre(m: &Value, avance: &dyn Fn(&str)) -> Option<Value> {
    let id = m.get("id").filter(|i| !i.is_null())?;
    let r = match m["method"].as_str()? {
        "initialize" => {
            let v = m["params"]["protocolVersion"].as_str().filter(|v| VERSIONS.contains(v)).unwrap_or(VERSIONS[0]);
            Ok(json!({
                "protocolVersion": v, "capabilities": {"tools": {"listChanged": false}},
                "serverInfo": {"name": "grenserveurs", "title": "GrenServeurs", "version": crate::VERSION},
                "instructions": "GrenServeurs gère les serveurs de la personne depuis ce PC. Commence par « serveurs » pour connaître leurs noms et leur état. Préfère un outil précis (services, applications, fichiers) à « commande » quand il existe. « commande » s'exécute en administrateur sur une vraie machine : avant d'effacer, d'arrêter un service utile ou d'éteindre, dis ce que tu vas faire et attends l'accord.",
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": OUTILS.iter().map(fiche_outil).collect::<Vec<_>>()})),
        "tools/call" => Ok(appeler(&m["params"], avance)),
        x => Err(json!({"code": -32601, "message": format!("méthode inconnue : {x}")})),
    };
    Some(match r {
        Ok(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": e}),
    })
}

pub fn servir() -> i32 {
    crate::activite::je_suis("ia");
    let sortie = Arc::new(Mutex::new(std::io::stdout()));
    let dire = move |v: &Value| {
        let mut o = sortie.lock().unwrap_or_else(|e| e.into_inner());
        let _ = o.write_all(format!("{v}\n").as_bytes()).and_then(|_| o.flush());
    };
    let en_cours = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    for l in std::io::stdin().lock().lines() {
        let Ok(l) = l else { break };
        if l.trim().is_empty() {
            continue;
        }
        let Ok(m) = serde_json::from_str::<Value>(&l) else {
            dire(&json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "JSON illisible"}}));
            continue;
        };
        // Chaque demande dans son fil : une installation n'empêche pas de regarder
        // un autre serveur.
        let (dire, en_cours) = (dire.clone(), en_cours.clone());
        en_cours.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        std::thread::spawn(move || {
            // Dire où on en est, une fois par seconde au plus : sans nouvelles,
            // certaines IA abandonnent au bout d'une minute.
            let jeton = m["params"]["_meta"]["progressToken"].clone();
            let compte = Mutex::new((Instant::now(), 0u64));
            let avance = |t: &str| {
                let mut c = compte.lock().unwrap_or_else(|e| e.into_inner());
                if !jeton.is_null() && c.0.elapsed() > Duration::from_secs(1) {
                    *c = (Instant::now(), c.1 + 1);
                    dire(&json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": {"progressToken": jeton, "progress": c.1, "message": t.chars().take(200).collect::<String>()}}));
                }
            };
            if let Some(r) = repondre(&m, &avance) {
                dire(&r);
            }
            en_cours.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        });
    }
    // L'IA est partie. Les réponses en route n'intéressent plus personne, sauf
    // si tout est arrivé d'un coup (un test, un tube) : on les laisse finir.
    let debut = Instant::now();
    while en_cours.load(std::sync::atomic::Ordering::SeqCst) > 0 && debut.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(20));
    }
    LIENS.fermer_tout();
    0
}

// ---- Le JSON à coller, et les IA de ce PC -----------------------------------------------

/// Ce que l'IA doit lancer.
fn entree(programme: &str) -> Value {
    json!({"command": programme, "args": ["mcp"]})
}

/// Le JSON que presque toutes les IA comprennent.
pub fn json_a_coller(programme: &str) -> String {
    serde_json::to_string_pretty(&json!({"mcpServers": {"grenserveurs": entree(programme)}})).unwrap_or_default()
}

/// Les IA installées ici qu'on sait brancher : (nom, son fichier de réglages).
fn connues() -> Vec<(&'static str, PathBuf)> {
    let m = crate::commun::maison();
    let claude = if cfg!(windows) { PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Claude") } else { m.join(".config/Claude") };
    [("Claude", claude.clone(), claude.join("claude_desktop_config.json")), ("Claude Code", m.join(".claude"), m.join(".claude.json")), ("Cursor", m.join(".cursor"), m.join(".cursor/mcp.json"))]
        .into_iter().filter(|(_, la, _)| la.is_dir()).map(|(n, _, f)| (n, f)).collect()
}

/// [{nom, branchee}] pour la fenêtre.
pub fn ia_du_pc() -> Vec<Value> {
    connues().iter().map(|(n, f)| {
        let v: Value = serde_json::from_str(&lire(f)).unwrap_or_default();
        json!({"nom": n, "branchee": v["mcpServers"]["grenserveurs"].is_object()})
    }).collect()
}

/// Claude Code réécrit sans cesse son fichier : on passe par sa commande.
fn claude_code(programme: &str, oui: bool) -> Result<(), String> {
    let m = crate::commun::maison();
    let exe = [m.join(".local/bin/claude"), m.join(".claude/local/claude")].into_iter().find(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "claude".into());
    let _ = crate::commun::reussit(&exe, &["mcp", "remove", "--scope", "user", "grenserveurs"]);
    if !oui || crate::commun::reussit(&exe, &["mcp", "add-json", "--scope", "user", "grenserveurs", &entree(programme).to_string()]) {
        return Ok(());
    }
    Err("La commande « claude » n'a pas répondu : copie plutôt le JSON à la main.".into())
}

/// Branche ou débranche une IA de ce PC, dans SON fichier de réglages. Tout le
/// reste du fichier est gardé ; s'il ne se lit pas, on n'y touche pas.
pub fn brancher(nom: &str, programme: &str, oui: bool) -> Result<(), String> {
    let (_, f) = connues().into_iter().find(|(n, _)| *n == nom).ok_or("Cette IA n'est pas installée ici.")?;
    if nom == "Claude Code" {
        return claude_code(programme, oui);
    }
    let texte = lire(&f);
    let mut v: Value = if texte.trim().is_empty() { json!({}) } else { serde_json::from_str(&texte).map_err(|_| format!("Les réglages de {nom} ne se lisent pas : copie plutôt le JSON à la main."))? };
    let refus = || format!("Les réglages de {nom} ont une forme inattendue : copie plutôt le JSON à la main.");
    let s = v.as_object_mut().ok_or_else(refus)?.entry("mcpServers").or_insert(json!({})).as_object_mut().ok_or_else(refus)?;
    if oui {
        s.insert("grenserveurs".into(), entree(programme));
    } else {
        s.remove("grenserveurs");
    }
    let copie = f.with_extension("avant-grenserveurs");
    if !texte.is_empty() && !copie.exists() {
        let _ = ecrire(&copie, &texte, true);
    }
    // Un réglage peut contenir des secrets : on garde ses droits, au plus étroit.
    ecrire(&f, &(serde_json::to_string_pretty(&v).map_err(|e| e.to_string())? + "\n"), true).map_err(|e| e.to_string())
}

#[cfg(test)]
mod essais {
    use super::*;

    fn parler(m: Value) -> Value {
        repondre(&m, &|_| {}).unwrap_or(Value::Null)
    }

    #[test]
    fn le_protocole() {
        let r = parler(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}));
        assert_eq!((r["result"]["protocolVersion"].as_str(), r["result"]["serverInfo"]["name"].as_str()), (Some("2025-06-18"), Some("grenserveurs")));
        assert_eq!(parler(json!({"id": 1, "method": "initialize", "params": {"protocolVersion": "1999-01-01"}}))["result"]["protocolVersion"], VERSIONS[0]);
        assert!(parler(json!({"method": "notifications/initialized"})).is_null(), "une notification n'a pas de réponse");
        assert_eq!(parler(json!({"id": "a", "method": "inconnue"}))["error"]["code"], -32601);
        let v = parler(json!({"id": 2, "method": "tools/list"}));
        let noms: std::collections::HashSet<&str> = v["result"]["tools"].as_array().unwrap().iter().map(|o| {
            assert_eq!(o["inputSchema"]["type"], "object");
            assert!(!(o["annotations"]["readOnlyHint"] == true && o["annotations"]["destructiveHint"] == true), "{}", o["name"]);
            o["name"].as_str().unwrap()
        }).collect();
        assert_eq!(noms.len(), OUTILS.len());
        let r = parler(json!({"id": 3, "method": "tools/call", "params": {"name": "commande", "arguments": {"serveur": "nas"}}}));
        assert!(r["result"]["isError"] == true && r["result"]["content"][0]["text"].as_str().unwrap().contains("Il manque « commande »"));
    }

    #[test]
    fn les_textes_trop_longs() {
        assert_eq!(couper("\u{1b}[31mrouge\u{1b}[0m\r\n"), "rouge\n");
        let t = couper(&format!("DEBUT{}FIN", "é".repeat(TEXTE_MAX * 2)));
        assert!(t.starts_with("DEBUT") && t.ends_with("FIN") && t.contains("signes sautés") && t.chars().count() < TEXTE_MAX + 100);
    }
}
