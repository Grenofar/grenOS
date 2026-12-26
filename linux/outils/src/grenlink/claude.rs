//! Claude Code depuis le téléphone (désactivé par défaut).
//!
//! Le PC fait tourner le vrai `claude` en mode non interactif
//! (`claude -p … --output-format stream-json`), dans le dossier de la
//! discussion, avec le mode de permission choisi dans la fenêtre grenOS. Les
//! discussions sont celles de Claude Code lui-même (~/.claude/projects) :
//! une discussion commencée au PC se reprend au téléphone, et l'inverse.
//!
//! Ce que le téléphone reçoit, une ligne JSON par événement :
//!   {"type":"session","id":…}            la discussion (nouvelle ou reprise)
//!   {"type":"texte","texte":…}           ce que Claude écrit
//!   {"type":"outil","nom":…,"resume":…}  une commande, un fichier lu ou modifié
//!   {"type":"fin","erreur":…?,"refus":[…]} la fin du tour

use crate::commun::{lire, maison};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// Le programme `claude` : dans le PATH, l'installation locale, ou celui que
/// l'app Claude pour ordinateur a posé (le plus récent).
pub fn programme() -> Option<PathBuf> {
    if let Some(chemin) = std::env::var_os("GRENOS_CLAUDE") {
        return Some(PathBuf::from(chemin));
    }
    for dossier in std::env::var("PATH").unwrap_or_default().split(':').filter(|d| !d.is_empty()) {
        let p = Path::new(dossier).join("claude");
        if est_executable(&p) {
            return Some(p);
        }
    }
    let m = maison();
    for p in [m.join(".local/bin/claude"), m.join(".claude/local/claude")] {
        if est_executable(&p) {
            return Some(p);
        }
    }
    // ~/.config/Claude/claude-code/<version>/<empreinte>/claude
    let racine = m.join(".config/Claude/claude-code");
    let mut trouves: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for version in fs::read_dir(&racine).into_iter().flatten().flatten() {
        for sous in fs::read_dir(version.path()).into_iter().flatten().flatten() {
            let p = sous.path().join("claude");
            if est_executable(&p) {
                let date = fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                trouves.push((date, p));
            }
        }
    }
    trouves.sort();
    trouves.pop().map(|(_, p)| p)
}

fn est_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(p).map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

/// Une commande `claude` propre : sans les variables d'une session Claude
/// qui l'aurait lancée (essais), qui la feraient se croire hébergée.
pub fn commande(programme: &Path) -> Command {
    let mut c = Command::new(programme);
    for (cle, _) in std::env::vars_os() {
        let k = cle.to_string_lossy();
        if k.starts_with("CLAUDE") || k.starts_with("ANTHROPIC") || k == "USE_LOCAL_OAUTH" || k == "USE_STAGING_OAUTH" {
            c.env_remove(&cle);
        }
    }
    c.stdin(Stdio::null());
    c
}

/// Vrai si `claude auth status` dit que la personne est connectée.
pub fn connecte(programme: &Path) -> bool {
    let Ok(sortie) = commande(programme).args(["auth", "status"]).output() else { return false };
    serde_json::from_slice::<Value>(&sortie.stdout)
        .ok()
        .and_then(|v| v.get("loggedIn").and_then(Value::as_bool))
        .unwrap_or(false)
}

fn racine_projets() -> PathBuf {
    maison().join(".claude/projects")
}

/// Le texte d'un message utilisateur, sans les blocs techniques (résultats
/// d'outils, rappels système, commandes internes).
fn texte_utilisateur(contenu: &Value) -> Option<String> {
    let brut = match contenu {
        Value::String(s) => s.clone(),
        Value::Array(blocs) => blocs
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return None,
    };
    let t = brut.trim();
    if t.is_empty() || t.starts_with('<') || t.starts_with("Caveat:") || t.starts_with("[Request interrupted") {
        return None;
    }
    Some(t.to_string())
}

/// Ce qu'un outil a fait, en une ligne : la commande, le fichier, le motif…
pub fn resume_outil(nom: &str, entree: &Value) -> String {
    let champ = |k: &str| entree.get(k).and_then(Value::as_str).map(str::to_string);
    let texte = match nom {
        "Bash" => champ("command"),
        "Read" | "Edit" | "Write" | "NotebookEdit" => champ("file_path").or_else(|| champ("notebook_path")),
        "Grep" | "Glob" => champ("pattern"),
        "WebFetch" => champ("url"),
        "WebSearch" => champ("query"),
        "Task" | "Agent" => champ("description"),
        _ => None,
    }
    .or_else(|| entree.as_object().and_then(|o| o.values().find_map(|v| v.as_str().map(str::to_string))))
    .unwrap_or_default();
    let ligne = texte.lines().next().unwrap_or("").to_string();
    if ligne.chars().count() > 160 { ligne.chars().take(157).collect::<String>() + "…" } else { ligne }
}

/// Une discussion, pour la liste du téléphone.
#[derive(Debug, Clone, PartialEq)]
pub struct Discussion {
    pub id: String,
    pub dossier: String,
    pub titre: String,
    pub date: u64,
}

/// Le dossier et le titre d'une discussion, lus dans ses premières lignes ;
/// un résumé (« summary ») ou un titre choisi passe avant la première question.
pub fn decrire(texte: &str) -> (String, String) {
    let mut dossier = String::new();
    let mut premiere = String::new();
    let mut titre = String::new();
    for l in texte.lines().take(400) {
        let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
        match v.get("type").and_then(Value::as_str) {
            Some("summary") => {
                if let Some(s) = v.get("summary").and_then(Value::as_str) {
                    titre = s.to_string();
                }
            }
            Some("custom-title") => {
                if let Some(s) = v.get("customTitle").and_then(Value::as_str) {
                    titre = s.to_string();
                }
            }
            Some("user") if premiere.is_empty() && v.get("isMeta").and_then(Value::as_bool) != Some(true) => {
                if dossier.is_empty() {
                    dossier = v.get("cwd").and_then(Value::as_str).unwrap_or("").to_string();
                }
                if let Some(t) = v.pointer("/message/content").and_then(texte_utilisateur) {
                    premiere = t;
                }
            }
            _ => {}
        }
        if dossier.is_empty() {
            if let Some(c) = v.get("cwd").and_then(Value::as_str) {
                dossier = c.to_string();
            }
        }
    }
    let titre = if titre.is_empty() { premiere } else { titre };
    let titre = titre.lines().next().unwrap_or("").chars().take(120).collect();
    (dossier, titre)
}

/// Les discussions les plus récentes, toutes dossiers confondus.
pub fn discussions(max: usize) -> Vec<Discussion> {
    let mut fichiers: Vec<(u64, PathBuf)> = Vec::new();
    for projet in fs::read_dir(racine_projets()).into_iter().flatten().flatten() {
        for f in fs::read_dir(projet.path()).into_iter().flatten().flatten() {
            let p = f.path();
            let nom = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !nom.ends_with(".jsonl") || nom.starts_with("agent-") {
                continue;
            }
            let date = f
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|d| d.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            fichiers.push((date, p));
        }
    }
    fichiers.sort_by(|a, b| b.0.cmp(&a.0));
    let mut sortie = Vec::new();
    for (date, p) in fichiers {
        if sortie.len() >= max {
            break;
        }
        let id = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
        let (dossier, titre) = decrire(&lire_debut(&p, 512 * 1024));
        if titre.is_empty() {
            continue;
        }
        sortie.push(Discussion { id, dossier, titre, date });
    }
    sortie
}

fn lire_debut(p: &Path, max: usize) -> String {
    use std::io::Read;
    let mut v = Vec::new();
    if let Ok(f) = fs::File::open(p) {
        let _ = f.take(max as u64).read_to_end(&mut v);
    }
    String::from_utf8_lossy(&v).into_owned()
}

/// Un identifiant de discussion valable : un UUID, rien qui sorte du dossier.
pub fn id_valide(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

pub fn fichier_discussion(id: &str) -> Option<PathBuf> {
    if !id_valide(id) {
        return None;
    }
    fs::read_dir(racine_projets())
        .ok()?
        .flatten()
        .map(|p| p.path().join(format!("{id}.jsonl")))
        .find(|p| p.is_file())
}

/// Les messages d'une discussion, tels que le téléphone les montre.
pub fn messages(texte: &str, max: usize) -> Vec<Value> {
    let mut sortie = Vec::new();
    for l in texte.lines() {
        let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
        if v.get("isSidechain").and_then(Value::as_bool) == Some(true) || v.get("isMeta").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        match v.get("type").and_then(Value::as_str) {
            Some("user") => {
                if let Some(t) = v.pointer("/message/content").and_then(texte_utilisateur) {
                    sortie.push(json!({"role": "user", "texte": t}));
                }
            }
            Some("assistant") => {
                for b in v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
                    match b.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            let t = b.get("text").and_then(Value::as_str).unwrap_or("").trim();
                            if !t.is_empty() {
                                sortie.push(json!({"role": "assistant", "texte": t}));
                            }
                        }
                        Some("tool_use") => {
                            let nom = b.get("name").and_then(Value::as_str).unwrap_or("outil");
                            let resume = resume_outil(nom, b.get("input").unwrap_or(&Value::Null));
                            sortie.push(json!({"role": "outil", "texte": resume, "nom": nom}));
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let debut = sortie.len().saturating_sub(max);
    sortie.split_off(debut)
}

pub fn lire_messages(id: &str, max: usize) -> Option<Vec<Value>> {
    fichier_discussion(id).map(|p| messages(&lire(p), max))
}

/// Les dossiers déjà utilisés, pour commencer une discussion au bon endroit.
pub fn dossiers() -> Vec<String> {
    let mut vus: Vec<String> = Vec::new();
    for d in discussions(80) {
        if !d.dossier.is_empty() && !vus.contains(&d.dossier) && Path::new(&d.dossier).is_dir() {
            vus.push(d.dossier);
        }
    }
    let m = maison().to_string_lossy().into_owned();
    if !vus.contains(&m) {
        vus.push(m);
    }
    vus
}

/// Lance un tour de Claude ; les lignes de stream-json arrivent sur stdout.
pub fn lancer(programme: &Path, dossier: &Path, message: &str, reprise: Option<&str>, mode: &str) -> std::io::Result<Child> {
    let mut c = commande(programme);
    // LE MESSAGE PAR L'ENTRÉE STANDARD (23 décembre), jamais en argument :
    // « - fais ceci » y était pris pour une option et refusé, et une vraie
    // option de `claude` aurait passé outre le mode de permission choisi sur
    // le PC. Il n'apparaît plus non plus dans la liste des processus.
    c.current_dir(dossier)
        .args(["-p", "--output-format", "stream-json", "--verbose", "--permission-mode", mode])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(id) = reprise {
        c.args(["--resume", id]);
    }
    let mut enfant = c.spawn()?;
    if let Some(mut entree) = enfant.stdin.take() {
        // Dans un fil : un long message ne tient pas dans le tube, et
        // `claude` peut écrire avant d'avoir tout lu.
        let message = message.to_string();
        std::thread::spawn(move || {
            use std::io::Write;
            let _ = entree.write_all(message.as_bytes());
        });
    }
    Ok(enfant)
}

/// Une ligne de stream-json devient zéro, un ou plusieurs événements.
pub fn traduire(ligne: &str) -> Vec<Value> {
    let Ok(v) = serde_json::from_str::<Value>(ligne) else { return Vec::new() };
    match v.get("type").and_then(Value::as_str) {
        Some("system") if v.get("subtype").and_then(Value::as_str) == Some("init") => {
            vec![json!({"type": "session", "id": v.get("session_id").cloned().unwrap_or(Value::Null)})]
        }
        Some("assistant") => {
            let mut e = Vec::new();
            for b in v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
                match b.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        let t = b.get("text").and_then(Value::as_str).unwrap_or("");
                        if !t.trim().is_empty() {
                            e.push(json!({"type": "texte", "texte": t}));
                        }
                    }
                    Some("tool_use") => {
                        let nom = b.get("name").and_then(Value::as_str).unwrap_or("outil");
                        e.push(json!({"type": "outil", "nom": nom, "resume": resume_outil(nom, b.get("input").unwrap_or(&Value::Null))}));
                    }
                    _ => {}
                }
            }
            e
        }
        Some("result") => {
            let erreur = v.get("is_error").and_then(Value::as_bool) == Some(true);
            let resultat = v.get("result").and_then(Value::as_str).unwrap_or("");
            let refus: Vec<Value> = v
                .get("permission_denials")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|d| {
                    let nom = d.get("tool_name").and_then(Value::as_str).unwrap_or("outil");
                    json!(format!("{nom} : {}", resume_outil(nom, d.get("tool_input").unwrap_or(&Value::Null))))
                })
                .collect();
            let mut fin = json!({"type": "fin", "refus": refus});
            if erreur {
                fin["erreur"] = json!(expliquer(resultat));
            }
            vec![fin]
        }
        _ => Vec::new(),
    }
}

/// Les erreurs connues, dites pour la personne.
pub fn expliquer(erreur: &str) -> String {
    if erreur.contains("Not logged in") || erreur.contains("/login") {
        return "Claude Code n'est pas connecté sur le PC. Sur le PC, ouvre un terminal et tape : claude auth login".into();
    }
    if erreur.is_empty() { "Claude s'est arrêté sur une erreur.".into() } else { erreur.to_string() }
}

/// Lit la sortie d'un tour de Claude et la passe à `envoyer`, événement par
/// événement. S'arrête d'envoyer si le téléphone est parti, mais laisse
/// Claude finir son tour : la discussion reste entière, à reprendre.
pub fn suivre(enfant: &mut Child, mut envoyer: impl FnMut(&Value) -> bool) -> bool {
    let mut fin_vue = false;
    let mut present = true;
    // Les erreurs dans un fil : leur tube plein (64 Ko) arrêtait `claude`
    // net, et le tour ne finissait jamais.
    let erreurs = enfant.stderr.take().map(|mut e| {
        std::thread::spawn(move || {
            use std::io::Read;
            let mut t = Vec::new();
            let _ = e.read_to_end(&mut t);
            String::from_utf8_lossy(&t).into_owned()
        })
    });
    if let Some(sortie) = enfant.stdout.take() {
        for l in BufReader::new(sortie).lines().map_while(Result::ok) {
            for e in traduire(&l) {
                fin_vue |= e["type"] == "fin";
                if present {
                    present = envoyer(&e);
                }
            }
        }
    }
    let erreurs = erreurs.and_then(|f| f.join().ok()).unwrap_or_default();
    let _ = enfant.wait();
    if !fin_vue && present {
        let derniere = erreurs.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("Claude s'est arrêté.");
        present = envoyer(&json!({"type": "fin", "erreur": expliquer(derniere), "refus": []}));
    }
    present
}

#[cfg(test)]
mod essais {
    use super::*;

    const DISCUSSION: &str = r#"{"type":"queue-operation","sessionId":"s"}
{"type":"user","cwd":"/home/lea/projet","isMeta":true,"message":{"role":"user","content":"<local-command-caveat>x</local-command-caveat>"}}
{"type":"user","cwd":"/home/lea/projet","message":{"role":"user","content":"Pourquoi le build casse ?"}}
{"type":"assistant","message":{"content":[{"type":"text","text":"Je regarde."},{"type":"tool_use","name":"Bash","input":{"command":"cargo build\nset -e"}}]}}
{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"ok"}]}}
{"type":"assistant","message":{"content":[{"type":"text","text":"Corrigé."}]}}
"#;

    #[test]
    fn description_et_messages() {
        let (dossier, titre) = decrire(DISCUSSION);
        assert_eq!(dossier, "/home/lea/projet");
        assert_eq!(titre, "Pourquoi le build casse ?");
        let m = messages(DISCUSSION, 100);
        let roles: Vec<_> = m.iter().map(|v| v["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["user", "assistant", "outil", "assistant"]);
        assert_eq!(m[2]["texte"], "cargo build");
        assert_eq!(messages(DISCUSSION, 2).len(), 2);
    }

    #[test]
    fn evenements() {
        let init = traduire(r#"{"type":"system","subtype":"init","session_id":"abc"}"#);
        assert_eq!(init[0], json!({"type":"session","id":"abc"}));
        let fin = traduire(r#"{"type":"result","is_error":true,"result":"Not logged in · Please run /login"}"#);
        assert!(fin[0]["erreur"].as_str().unwrap().contains("claude auth login"));
        let refus = traduire(r#"{"type":"result","is_error":false,"result":"x","permission_denials":[{"tool_name":"Bash","tool_input":{"command":"rm -rf build"}}]}"#);
        assert_eq!(refus[0]["refus"][0], "Bash : rm -rf build");
        assert!(refus[0].get("erreur").is_none());
    }

    /// Un faux `claude` : il dit ses arguments, puis ce qu'il a reçu.
    #[test]
    fn un_tour_entier() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("grenlink-claude-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let p = d.join("claude");
        // 200 Ko d'erreurs d'abord : le tour doit finir quand même.
        fs::write(&p, "#!/bin/sh\nhead -c 200000 /dev/zero | tr '\\0' x >&2\nprintf '%s\\n' \"$*\" > arguments\ncat > message\necho '{\"type\":\"result\",\"is_error\":false}'\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        let message = format!("--dangerously-skip-permissions\n{}", "é".repeat(100_000));
        let mut enfant = lancer(&p, &d, &message, Some("abc-1"), "plan").unwrap();
        let mut recus = Vec::new();
        assert!(suivre(&mut enfant, |e| { recus.push(e.clone()); true }));
        assert_eq!(recus, vec![json!({"type": "fin", "refus": []})]);
        assert_eq!(lire(d.join("message")), message);
        let arguments = lire(d.join("arguments"));
        assert_eq!(arguments.trim(), "-p --output-format stream-json --verbose --permission-mode plan --resume abc-1");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn identifiants() {
        assert!(id_valide("fec1fba4-45d1-4712-888d-2c88740386f8"));
        assert!(!id_valide("../../etc/passwd"));
        assert!(!id_valide(""));
    }
}
