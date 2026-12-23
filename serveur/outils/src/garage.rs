//! Le stockage commun, côté serveur : Garage (Deuxfleurs, AGPL), réglé pour
//! grenOS. Garage range chaque fichier en morceaux sur plusieurs serveurs, et
//! n'importe lequel d'entre eux sait le rendre en entier.
//!
//! Garage n'est pas modifié : ses corrections de sécurité arrivent telles
//! quelles. Ce qui est à nous, c'est tout ce qu'il faut faire à la main
//! d'habitude — l'installer, écrire ses réglages, réunir les serveurs, répartir
//! la place, créer les clés — et que le PC principal commande d'un clic.
//!
//! Il n'y a pas de port d'administration : on lui parle par sa commande
//! (`garage json-api`), qui passe par le secret du groupe.

use crate::commun::{lire, reussit, sortie};
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

pub const PAQUET: &str = "grenos-garage";
const SERVICE: &str = "grenos-garage.service";
const CONF: &str = "/etc/grenos-serveur/garage.toml";
const CLES: &str = "/etc/grenos-serveur/commun.json";
const DONNEES: &str = "/var/lib/garage";
/// Le nom du seau, et celui de la clé dont GrenServeurs se sert.
pub const SEAU: &str = "commun";
const NOTRE_CLE: &str = "GrenServeurs";
pub const PORT_S3: u16 = 3900;
const PORT_RPC: u16 = 3901;

/// Une question à Garage, par sa propre commande. La charge passe par l'entrée,
/// jamais dans les arguments : `ps` les montrerait à tout le monde.
fn demander(point: &str, charge: Value) -> Result<Value, String> {
    demander_en(45, point, charge)
}

/// Quand un serveur vient de mourir, Garage attend sa réponse, jusqu'à ce qu'il
/// s'en rende compte : au-delà de `secondes`, on n'attend plus avec lui.
fn demander_en(secondes: u32, point: &str, charge: Value) -> Result<Value, String> {
    // Sans charge, on n'en passe pas du tout : « null » n'est pas accepté partout.
    let args: &[&str] = if charge.is_null() { &["json-api", point] } else { &["json-api", point, "-"] };
    let mut e = Command::new("timeout").arg(secondes.to_string()).arg("garage").args(args).env("GARAGE_CONFIG_FILE", CONF).env("RUST_LOG", "error")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|_| "Garage n'est pas installé sur ce serveur.".to_string())?;
    if let Some(mut i) = e.stdin.take().filter(|_| !charge.is_null()) {
        let _ = i.write_all(charge.to_string().as_bytes());
    }
    let o = e.wait_with_output().map_err(|e| e.to_string())?;
    if o.status.success() {
        return serde_json::from_slice(&o.stdout).map_err(|_| format!("Garage a répondu quelque chose d'illisible ({point})."));
    }
    match o.status.code() {
        Some(124) => return Err("Garage met trop longtemps à répondre : un serveur vient peut-être de s'éteindre. Réessaie dans une minute.".into()),
        Some(127) => return Err("Garage n'est pas installé sur ce serveur.".into()),
        _ => {}
    }
    let err = String::from_utf8_lossy(&o.stderr);
    Err(format!("Garage : {}", err.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("il a refusé, sans dire pourquoi").trim()))
}

/// Pourquoi ce serveur ne peut pas en faire partie, s'il ne peut pas.
fn empechement() -> Option<&'static str> {
    if cfg!(windows) {
        Some("Garage n'existe pas pour Windows : ce PC peut s'en servir, mais pas en garder une partie.")
    } else if crate::commun::conteneur() || !std::path::Path::new("/run/systemd/system").exists() {
        Some("Ce serveur est un conteneur : il n'a pas de quoi garder Garage allumé.")
    } else {
        None
    }
}

fn champ<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

#[cfg(unix)]
fn libre() -> u64 {
    crate::etat::disques().iter().filter(|(p, ..)| DONNEES.starts_with(p.trim_end_matches('/'))).max_by_key(|(p, ..)| p.len()).map(|(_, t, u)| t.saturating_sub(*u)).unwrap_or(0)
}

/// Jamais demandé : `empechement` a déjà dit non pour Windows.
#[cfg(windows)]
fn libre() -> u64 {
    0
}

pub fn etat() -> Value {
    let mut v = json!({"possible": true, "installe": false, "reuni": false, "libre": 0, "adresses": crate::appairage::adresses_locales().iter().map(|(a, _)| a.to_string()).collect::<Vec<_>>()});
    if let Some(r) = empechement() {
        v["possible"] = json!(false);
        v["raison"] = json!(r);
        return v;
    }
    v["installe"] = json!(sortie("garage", &["--version"]).0);
    v["libre"] = json!(libre());
    if !std::path::Path::new(CONF).exists() {
        return v;
    }
    let conf = lire(CONF);
    let valeur = |k: &str| conf.lines().find_map(|l| l.strip_prefix(k)).map(|x| x.trim_matches(|c: char| c == '"' || c == ' ' || c == '=').to_string()).unwrap_or_default();
    v["copies"] = json!(valeur("replication_factor").parse::<u8>().unwrap_or(0));
    v["adresse"] = json!(valeur("rpc_public_addr").split(':').next().unwrap_or(""));
    v["id"] = json!(identite().split('@').next().unwrap_or(""));
    v["actif"] = json!(reussit("systemctl", &["is-active", "--quiet", SERVICE]));
    let (Ok(statut), Ok(sante), Ok(plan)) = (demander("GetClusterStatus", json!(null)), demander("GetClusterHealth", json!(null)), demander("GetClusterLayout", json!(null))) else {
        return v;
    };
    let roles = plan["roles"].as_array().cloned().unwrap_or_default();
    v["sante"] = json!({"etat": sante["status"], "bonnes": sante["partitionsAllOk"], "utilisables": sante["partitionsQuorum"], "total": sante["partitions"]});
    v["serveurs"] = statut["nodes"].as_array().into_iter().flatten().filter(|n| !n["role"].is_null() || n["draining"] == true).map(|n| {
        let r = roles.iter().find(|r| r["id"] == n["id"]).cloned().unwrap_or_default();
        json!({
            "id": n["id"], "nom": r["tags"][0].as_str().or(n["role"]["tags"][0].as_str()).or(n["hostname"].as_str()).unwrap_or("?"),
            "adresse": champ(n, "addr").split(':').next().unwrap_or(""), "vivant": n["isUp"], "part": n["draining"], "capacite": r["capacity"],
            // La place que ses morceaux occupent, au plus : sa part de l'ensemble.
            "parts": r["storedPartitions"], "libre": n["dataPartition"]["available"],
            // Les morceaux qu'il doit encore vérifier, copier ou jeter. Garage
            // laisse passer une minute avant de s'y mettre : tant que ce n'est
            // pas zéro, un déménagement n'est PAS fini.
            "reste": n["resyncQueueLen"],
        })
    }).collect();
    // Un serveur retiré pendant qu'il était éteint se rallume avec ses réglages :
    // il connaît le plan, mais n'en est plus.
    v["reuni"] = json!(v["serveurs"].as_array().into_iter().flatten().any(|x| x["id"] == v["id"]));
    // Plus d'une version du plan encore en service : des morceaux déménagent.
    v["demenage"] = json!(demander("GetClusterLayoutHistory", json!(null)).ok().and_then(|h| h["versions"].as_array().map(|x| x.iter().filter(|x| x["status"] != "Historical").count() > 1)).unwrap_or(false));
    if let Ok(s) = demander_en(8, "GetBucketInfo", json!({"globalAlias": SEAU})) {
        v["octets"] = s["bytes"].clone();
        v["fichiers"] = s["objects"].clone();
    }
    v["port"] = json!(PORT_S3);
    v
}

/// « 2a8c…@192.168.1.20:3901 »
fn identite() -> String {
    let (bien, id) = sortie("env", &[&format!("GARAGE_CONFIG_FILE={CONF}"), "RUST_LOG=error", "garage", "node", "id", "-q"]);
    if bien { id.trim().to_string() } else { String::new() }
}

/// Le script d'installation : notre paquet, de notre dépôt. Un GrenServeurs
/// posé à la main (le .deb du site) n'a pas encore ce dépôt : on l'ajoute, au
/// même endroit et avec la même clé que GrenPlace, sinon apt verrait le même
/// dépôt signé de deux façons et refuserait tout.
pub fn script_installer() -> String {
    let base = crate::applis::script("installer", &[PAQUET.to_string()]).unwrap_or_default();
    format!(
        "if command -v garage >/dev/null; then echo 'Garage est déjà là.'; exit 0; fi; \
         d=/etc/apt/sources.list.d; k=/usr/share/keyrings/grenserveurs-archive-keyring.gpg; \
         if [ ! -e $d/grenos-serveur.list ] && [ ! -e $d/grenserveurs.list ]; then \
         install -D -m 644 /usr/share/grenos-serveur/grenos-apt.gpg $k && \
         echo \"deb [arch=amd64 signed-by=$k] https://github.com/Grenofar/grenOS/releases/download/depot-serveur ./\" > $d/grenserveurs.list; fi; {base}"
    )
}

/// Les réglages de Garage, et son service allumé. Rend son identité.
fn preparer(secret: &str, copies: u64, adresse: &str) -> Result<Value, String> {
    if secret.len() != 64 || !secret.bytes().all(|b| b.is_ascii_hexdigit()) || !(1..=3).contains(&copies) {
        return Err("réglages refusés".into());
    }
    let adresse: std::net::Ipv4Addr = adresse.parse().map_err(|_| "Il faut l'adresse de ce serveur sur le réseau, comme 192.168.1.20.".to_string())?;
    if std::path::Path::new(CONF).exists() && !lire(CONF).contains(secret) {
        if parti() {
            quitter()?;
            return preparer(secret, copies, &adresse.to_string());
        }
        return Err("Ce serveur fait déjà partie d'un autre stockage commun.".into());
    }
    let texte = format!(
        "# Écrit par GrenServeurs. Le secret réunit les serveurs : ne le montre pas.\n\
         metadata_dir = \"{DONNEES}/meta\"\ndata_dir = \"{DONNEES}/data\"\ndb_engine = \"sqlite\"\n\
         replication_factor = {copies}\nrpc_bind_addr = \"0.0.0.0:{PORT_RPC}\"\nrpc_public_addr = \"{adresse}:{PORT_RPC}\"\nrpc_secret = \"{secret}\"\n\
         # Cinq minutes d'habitude, pour des serveurs au bout du monde. Garage attend\n\
         # le double avant de refaire une copie : ici, une minute au lieu de dix.\n\
         rpc_timeout_msec = 30000\n\n\
         [s3_api]\ns3_region = \"garage\"\napi_bind_addr = \"0.0.0.0:{PORT_S3}\"\n"
    );
    crate::commun::ecrire(CONF, &texte, true).map_err(|e| e.to_string())?;
    crate::hote::ufw_ouvrir(PORT_RPC, "grenOS, stockage commun");
    crate::hote::ufw_ouvrir(PORT_S3, "grenOS, stockage commun");
    if !reussit("systemctl", &["enable", SERVICE]) || !reussit("systemctl", &["restart", SERVICE]) {
        return Err("Garage n'a pas démarré. Son journal dit pourquoi.".into());
    }
    for _ in 0..40 {
        let id = identite();
        if id.contains('@') && demander("GetClusterHealth", json!(null)).is_ok() {
            return Ok(json!({"id": id}));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Err("Garage ne répond pas. Son journal dit pourquoi.".into())
}

fn appliquer(roles: Vec<Value>) -> Result<u64, String> {
    let v = demander("GetClusterLayout", json!(null))?["version"].as_u64().unwrap_or(0) + 1;
    demander("UpdateClusterLayout", json!({"roles": roles}))?;
    demander("ApplyClusterLayout", json!({"version": v})).map_err(|e| {
        // Un plan refusé ne doit pas rester en attente et se mêler au suivant.
        let _ = demander("RevertClusterLayout", json!(null));
        if e.contains("replication") || e.contains("nodes") { "Il n'y a pas assez de serveurs, ou pas assez de place, pour ce nombre de copies.".into() } else { e }
    })?;
    Ok(v)
}

/// Présente d'autres serveurs à celui-ci. Garage finirait par les faire se
/// connaître, mais trop tard : un plan appliqué avant échoue à se propager.
fn connaitre(noeuds: &[Value]) -> Result<(), String> {
    let r = demander("ConnectClusterNodes", json!(noeuds.iter().map(|n| champ(n, "id")).collect::<Vec<_>>()))?;
    for (n, x) in noeuds.iter().zip(r.as_array().into_iter().flatten()) {
        if x["success"] != true {
            return Err(format!("« {} » et « {} » ne se joignent pas. Sont-ils sur le même réseau ?", crate::commun::nom_machine(), champ(n, "nom")));
        }
    }
    Ok(())
}

/// Fait entrer des serveurs dans le groupe, depuis l'un d'eux. Rend la clé dont
/// GrenServeurs se sert, à donner à chacun.
fn reunir(noeuds: &[Value]) -> Result<Value, String> {
    connaitre(noeuds)?;
    appliquer(noeuds.iter().map(|n| {
        let id = champ(n, "id").split('@').next().unwrap_or("");
        // Une zone par serveur : deux copies ne sont jamais sur la même machine.
        json!({"id": id, "zone": format!("z{}", &id[..id.len().min(12)]), "capacity": n["capacite"].as_u64().unwrap_or(0).max(1_000_000_000), "tags": [champ(n, "nom")]})
    }).collect())?;
    for _ in 0..60 {
        if demander("GetClusterHealth", json!(null)).is_ok_and(|s| s["status"] == "healthy") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    notre_cle()
}

fn seau() -> Result<String, String> {
    let s = demander("GetBucketInfo", json!({"globalAlias": SEAU})).or_else(|_| demander("CreateBucket", json!({"globalAlias": SEAU})))?;
    Ok(champ(&s, "id").to_string())
}

fn creer_cle(nom: &str, ecrire: bool) -> Result<Value, String> {
    let k = demander("CreateKey", json!({"name": nom}))?;
    demander("AllowBucketKey", json!({"bucketId": seau()?, "accessKeyId": k["accessKeyId"], "permissions": {"read": true, "write": ecrire, "owner": false}}))?;
    let hotes: Vec<String> = demander("GetClusterStatus", json!(null))?["nodes"].as_array().into_iter().flatten().filter(|n| n["isUp"] == true)
        .filter_map(|n| Some(format!("{}:{PORT_S3}", champ(n, "addr").split(':').next().filter(|a| !a.is_empty())?))).collect();
    crate::s3::attendre_cle(&hotes, champ(&k, "accessKeyId"), champ(&k, "secretAccessKey"));
    Ok(json!({"acces": k["accessKeyId"], "secret": k["secretAccessKey"], "nom": nom, "ecrire": ecrire}))
}

fn notre_cle() -> Result<Value, String> {
    seau()?;
    let la = demander("ListKeys", json!(null))?.as_array().into_iter().flatten().find(|k| k["name"] == NOTRE_CLE).map(|k| k["id"].clone());
    match la {
        Some(id) => demander("GetKeyInfo", json!({"id": id, "showSecretKey": true})).map(|k| json!({"acces": k["accessKeyId"], "secret": k["secretAccessKey"]})),
        None => creer_cle(NOTRE_CLE, true),
    }
}

/// Les clés que la personne a données à ses programmes (la nôtre n'y est pas).
fn cles() -> Result<Value, String> {
    let v = demander("ListKeys", json!(null))?;
    let mut r = Vec::new();
    for k in v.as_array().into_iter().flatten().filter(|k| k["name"] != NOTRE_CLE) {
        let d = demander("GetKeyInfo", json!({"id": k["id"], "showSecretKey": true}))?;
        r.push(json!({"nom": k["name"], "acces": d["accessKeyId"], "secret": d["secretAccessKey"], "ecrire": d["buckets"].as_array().into_iter().flatten().any(|b| b["permissions"]["write"] == true)}));
    }
    Ok(Value::Array(r))
}

/// Fait sortir un serveur. Vivant, il rend d'abord ses morceaux aux autres
/// (`part` reste vrai pendant ce temps) ; mort, on n'attend plus rien de lui.
fn retirer(id: &str) -> Result<Value, String> {
    // Déjà demandé (la fenêtre s'est fermée en route) : il n'y a qu'à finir.
    if demander("GetClusterLayout", json!(null))?["roles"].as_array().into_iter().flatten().any(|r| r["id"] == id) {
        appliquer(vec![json!({"id": id, "remove": true})])?;
    }
    Ok(json!(true))
}

/// N'attend plus la réponse d'un serveur mort pour finir le déménagement. Garage
/// le croit vivant pendant près d'une minute : c'est le PC qui redemande, jusqu'à
/// ce que ce soit vrai.
fn oublier(id: &str) -> Result<Value, String> {
    if demander("GetClusterStatus", json!(null))?["nodes"].as_array().into_iter().flatten().any(|n| n["id"] == id && n["isUp"] == true) {
        return Ok(json!(false));
    }
    let v = demander("GetClusterLayout", json!(null))?["version"].clone();
    demander("ClusterLayoutSkipDeadNodes", json!({"version": v, "allowMissingData": true})).map(|_| json!(true))
}

/// Ce serveur a-t-il été retiré de son stockage commun ? Dans le doute (Garage
/// éteint, plan illisible), non : la réponse permet d'effacer ses morceaux.
fn parti() -> bool {
    let e = etat();
    e["sante"].is_object() && e["reuni"] == false && e["serveurs"].as_array().is_some_and(|s| !s.is_empty())
}

/// Ce serveur n'en fait plus partie : Garage s'arrête et rend la place.
fn quitter() -> Result<Value, String> {
    reussit("systemctl", &["disable", "--now", SERVICE]);
    for f in [CONF, CLES] {
        let _ = std::fs::remove_file(f);
    }
    // systemd range l'état d'un service sans compte fixe dans « private » ;
    // /var/lib/garage n'en est qu'un lien.
    for d in ["/var/lib/private/garage", DONNEES] {
        let _ = std::fs::remove_dir_all(d);
        let _ = std::fs::remove_file(d);
    }
    crate::hote::ufw_fermer(PORT_RPC);
    crate::hote::ufw_fermer(PORT_S3);
    Ok(json!(true))
}

/// Sur quels serveurs est ce fichier ? Ses morceaux ; chaque serveur dit
/// ensuite combien il en a (`morceaux`).
fn ou(chemin: &str) -> Result<Value, String> {
    let o = demander("InspectObject", json!({"bucketId": seau()?, "key": crate::s3::cle(chemin)?})).map_err(|_| "Ce fichier n'existe plus.".to_string())?;
    let v = o["versions"].as_array().and_then(|v| v.iter().rfind(|v| v["aborted"] != true && v["deleteMarker"] != true)).cloned().unwrap_or_default();
    // Un même morceau peut revenir deux fois dans un fichier : il n'est rangé qu'une.
    let blocs: std::collections::BTreeSet<&str> = v["blocks"].as_array().into_iter().flatten().filter_map(|b| b["hash"].as_str()).collect();
    Ok(json!({"blocs": blocs, "taille": v["size"]}))
}

fn a_morceau(h: &str) -> bool {
    let base = format!("{DONNEES}/data/{}/{}/{h}", h.get(..2).unwrap_or(""), h.get(2..4).unwrap_or(""));
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()) && (std::path::Path::new(&base).exists() || std::path::Path::new(&format!("{base}.zst")).exists())
}

/// Tous les morceaux rangés sur ce serveur. Au-delà de 300 000 (300 Go), on ne
/// les compte plus un par un.
fn tous_les_morceaux() -> Value {
    let mut v = Vec::new();
    let sous = |d: &std::path::Path| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    for a in sous(std::path::Path::new(&format!("{DONNEES}/data"))) {
        for b in sous(&a) {
            v.extend(sous(&b).iter().filter_map(|f| f.file_name()?.to_str()?.split('.').next().filter(|h| h.len() == 64).map(String::from)));
            if v.len() > 300_000 {
                return Value::Null;
            }
        }
    }
    json!(v)
}

pub fn traiter(d: &Value) -> Result<Value, String> {
    let action = champ(d, "action");
    if action == "etat" {
        return Ok(etat());
    }
    if let Some(r) = empechement() {
        return Err(r.into());
    }
    match action {
        "preparer" => preparer(champ(d, "secret"), d["copies"].as_u64().unwrap_or(0), champ(d, "adresse")),
        "reunir" => reunir(d["noeuds"].as_array().map(Vec::as_slice).unwrap_or(&[])),
        "connaitre" => connaitre(d["noeuds"].as_array().map(Vec::as_slice).unwrap_or(&[])).map(|_| json!(true)),
        "cle" => crate::commun::ecrire(CLES, &json!({"acces": d["acces"], "secret": d["secret"]}).to_string(), true).map(|_| json!(true)).map_err(|e| e.to_string()),
        // Pour qu'un nouveau venu reçoive les mêmes réglages.
        "secret" => {
            let secret = lire(CONF).lines().find_map(|l| l.strip_prefix("rpc_secret = ")).map(|x| x.trim_matches('"').to_string()).ok_or("Ce serveur n'a pas de stockage commun.")?;
            Ok(json!({"secret": secret, "cle": notre_cle()?}))
        }
        // « noeud », pas « id » : celui-là est le numéro du message.
        "retirer" => retirer(champ(d, "noeud")),
        "oublier" => oublier(champ(d, "noeud")),
        "quitter" => quitter(),
        "cles" => cles(),
        "cle_creer" => {
            let nom = crate::commun::nom_propre(champ(d, "nom")).filter(|n| n != NOTRE_CLE).ok_or("Ce nom n'est pas valable.")?;
            creer_cle(&nom, d["ecrire"] == true)
        }
        "cle_effacer" => {
            let id = champ(d, "acces");
            if demander("GetKeyInfo", json!({"id": id}))?["name"] == NOTRE_CLE {
                return Err("Cette clé est celle de GrenServeurs.".into());
            }
            demander("DeleteKey", json!({"id": id})).map(|_| json!(true))
        }
        "ou" => ou(champ(d, "chemin")),
        "morceaux" => Ok(json!(d["blocs"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|h| a_morceau(h)).count())),
        "tous" => Ok(tous_les_morceaux()),
        // Pour chaque morceau demandé, « 1 » s'il est ici, « 0 » sinon.
        "presents" => Ok(json!(d["blocs"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|h| if a_morceau(h) { '1' } else { '0' }).collect::<String>())),
        _ => Err("Ce serveur ne connaît pas cette demande : mets-le à jour.".into()),
    }
}

/// La clé de GrenServeurs sur ce serveur : (accès, secret).
pub fn cle_locale() -> Result<(String, String), String> {
    let v: Value = serde_json::from_str(&lire(CLES)).map_err(|_| "Ce serveur n'a pas de stockage commun.".to_string())?;
    Ok((champ(&v, "acces").into(), champ(&v, "secret").into()))
}
