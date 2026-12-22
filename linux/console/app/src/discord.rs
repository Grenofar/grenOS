//! « Se connecter avec Discord » : ton pseudo, et tes serveurs à choisir dans
//! une liste au lieu de taper un identifiant de dix-huit chiffres.
//!
//! OAuth2 avec PKCE, sans clé secrète : l'application « grenOS » du portail de
//! Discord est un « client public », son identifiant n'est pas un secret. La
//! page d'accord s'ouvre dans le navigateur choisi ; Discord y renvoie un code
//! à la Console (127.0.0.1, ce PC seulement), qui l'échange contre un jeton.
//! La Console ne voit jamais le mot de passe.
//!
//! Le jeton reste sur ce PC (~/.config/grenos-console/discord.json, 0600) et ne
//! va qu'à Discord. Il ne sait que lire : le profil et la liste des serveurs.
//! Les amis demandent le « Social SDK » de Discord : pas encore.

use crate::systeme::{dire, maison};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const CLIENT: &str = "1578455940729147564";
/// Écrite telle quelle dans le portail de Discord, port compris.
const PORT: u16 = 47623;
const RETOUR: &str = "http%3A%2F%2F127.0.0.1%3A47623%2Fcallback";
const PORTEES: &str = "identify%20guilds";
const API: &str = "https://discord.com/api/v10";

#[derive(Serialize, Deserialize, Clone)]
struct Jeton { acces: String, suite: String, fin: u64 }

#[derive(Serialize)]
pub struct Serveur { id: String, nom: String, en_ligne: u64 }

#[derive(Serialize)]
pub struct CompteDiscord { connecte: bool, pseudo: Option<String>, avatar: Option<String>, serveurs: Vec<Serveur> }

fn chemin() -> PathBuf { maison().join(".config/grenos-console/discord.json") }

fn maintenant() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

/// Du hasard du noyau, écrit en lettres permises dans une adresse.
fn hasard(octets: usize) -> Result<String, String> {
    let mut b = vec![0u8; octets];
    fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| e.to_string())?;
    Ok(base64url(&b))
}

fn base64url(b: &[u8]) -> String {
    const L: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut s = String::new();
    for m in b.chunks(3) {
        let n = (m[0] as u32) << 16 | (*m.get(1).unwrap_or(&0) as u32) << 8 | *m.get(2).unwrap_or(&0) as u32;
        for i in 0..=m.len() { s.push(L[(n >> (18 - 6 * i)) as usize & 63] as char); }
    }
    s
}

/// Ce que PKCE envoie d'avance : l'empreinte d'une phrase dite à la fin.
fn defi(phrase: &str) -> String { base64url(&Sha256::digest(phrase.as_bytes())) }

/// Rien d'autre que ce qu'un code ou un jeton contient : il entre dans la
/// configuration de curl et dans une adresse.
fn sain(t: &str) -> bool { !t.is_empty() && t.len() < 600 && t.chars().all(|c| c.is_ascii_alphanumeric() || "-_.~".contains(c)) }

/// Un appel à Discord. Jeton et codes passent par l'entrée de curl, pas par sa
/// ligne de commande : `ps` ne les montre pas.
fn appel(chemin: &str, jeton: Option<&str>, corps: Option<&str>) -> Option<serde_json::Value> {
    let mut c = format!("url = \"{API}{chemin}\"\n");
    if let Some(j) = jeton { c += &format!("header = \"Authorization: Bearer {j}\"\n"); }
    if let Some(d) = corps { c += &format!("data = \"{d}\"\n"); }
    let mut p = Command::new("curl")
        .args(["-fsS", "--proto", "=https", "--max-time", "15", "-A", concat!("grenOS-Console/", env!("CARGO_PKG_VERSION")), "-K", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    p.stdin.take()?.write_all(c.as_bytes()).ok()?;
    let r = p.wait_with_output().ok().filter(|r| r.status.success())?;
    if r.stdout.is_empty() { return Some(serde_json::Value::Null); }
    serde_json::from_slice(&r.stdout).ok()
}

fn jeton_de(v: &serde_json::Value) -> Option<Jeton> {
    let t = |c: &str| v[c].as_str().filter(|t| sain(t)).map(String::from);
    Some(Jeton { acces: t("access_token")?, suite: t("refresh_token")?, fin: maintenant() + v["expires_in"].as_u64()? })
}

fn garder(j: &Jeton) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let f = chemin();
    fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    // À côté, puis à sa place : jamais un jeton à moitié écrit.
    let neuf = f.with_extension("neuf");
    let _ = fs::remove_file(&neuf);
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&neuf)
        .and_then(|mut o| o.write_all(serde_json::to_string(j).unwrap_or_default().as_bytes())).map_err(|e| e.to_string())?;
    fs::rename(&neuf, &f).map_err(|e| e.to_string())
}

/// Le jeton, renouvelé la veille de sa fin (il dure une semaine).
fn jeton() -> Option<Jeton> {
    static UN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _seul = UN.lock().unwrap();
    let j: Jeton = serde_json::from_str(&fs::read_to_string(chemin()).ok()?).ok()?;
    if j.fin > maintenant() + 86400 { return Some(j); }
    let v = appel("/oauth2/token", None, Some(&format!("client_id={CLIENT}&grant_type=refresh_token&refresh_token={}", j.suite)));
    match v.as_ref().and_then(jeton_de) {
        Some(n) => { let _ = garder(&n); Some(n) }
        // Sans réseau, l'ancien sert encore s'il n'est pas fini.
        None => (j.fin > maintenant()).then_some(j),
    }
}

/// Ce que le navigateur demande à la Console : le code, un refus, ou rien d'utile.
#[derive(Debug, PartialEq)]
enum Reponse { Code(String), Refus, Autre }

fn lire_retour(requete: &str, etat: &str) -> Reponse {
    let Some(adresse) = requete.strip_prefix("GET /callback?").and_then(|r| r.split_whitespace().next()) else { return Reponse::Autre };
    let v = |nom: &str| adresse.split('&').filter_map(|p| p.split_once('=')).find(|(n, _)| *n == nom).map(|(_, v)| v);
    // Pas notre demande : une autre page essaie de nous glisser son code.
    if v("state") != Some(etat) { return Reponse::Autre; }
    match v("code") { Some(c) if sain(c) => Reponse::Code(c.into()), _ => Reponse::Refus }
}

fn repondre(mut flux: TcpStream, r: &Reponse) {
    let (code, titre, texte) = match r {
        Reponse::Code(_) => ("200 OK", "C'est fait", "Discord est relié à grenOS Console. Tu peux fermer cette page."),
        Reponse::Refus => ("200 OK", "Pas de souci", "Rien n'a été relié. Tu peux fermer cette page."),
        Reponse::Autre => ("404 Not Found", "Rien ici", ""),
    };
    let page = format!("<!doctype html><html lang=\"fr\"><meta charset=\"utf-8\"><title>grenOS Console</title><body style=\"margin:0;height:100vh;display:grid;place-content:center;text-align:center;background:#05060a;color:#eef0f7;font:20px sans-serif\"><h1>{titre}</h1><p>{texte}</p></body></html>");
    let _ = flux.write_all(format!("HTTP/1.1 {code}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{page}", page.len()).as_bytes());
}

/// Chaque essai a son numéro : un nouveau remplace celui qui attend encore.
static ESSAI: AtomicUsize = AtomicUsize::new(0);

/// Attendre le retour du navigateur, cinq minutes au plus.
fn attendre(ecoute: &TcpListener, etat: &str, moi: usize) -> Result<String, String> {
    let debut = Instant::now();
    while debut.elapsed() < Duration::from_secs(300) {
        if ESSAI.load(Ordering::SeqCst) != moi { return Err(String::new()); }
        let Ok((mut flux, _)) = ecoute.accept() else { std::thread::sleep(Duration::from_millis(150)); continue };
        let _ = flux.set_nonblocking(false);
        let _ = flux.set_read_timeout(Some(Duration::from_secs(3)));
        let mut t = [0u8; 4096];
        let n = flux.read(&mut t).unwrap_or(0);
        let r = lire_retour(&String::from_utf8_lossy(&t[..n]), etat);
        repondre(flux, &r);
        match r { Reponse::Code(c) => return Ok(c), Reponse::Refus => return Err("Discord n'a pas été relié : tu as refusé.".into()), Reponse::Autre => {} }
    }
    Err("Discord n'a pas répondu. Réessaie.".into())
}

/// Tout le chemin ; `ouvrir` montre la page d'accord de Discord.
fn relier(ouvrir: impl FnOnce(&str) -> Result<(), String>) -> Result<(), String> {
    let moi = ESSAI.fetch_add(1, Ordering::SeqCst) + 1;
    // L'essai d'avant rend sa place en un instant.
    let ecoute = (0..10).find_map(|_| TcpListener::bind(("127.0.0.1", PORT)).ok().or_else(|| { std::thread::sleep(Duration::from_millis(150)); None }))
        .ok_or("Un autre programme gêne la connexion à Discord.")?;
    ecoute.set_nonblocking(true).map_err(|e| e.to_string())?;
    let (phrase, etat) = (hasard(48)?, hasard(24)?);
    ouvrir(&format!("https://discord.com/oauth2/authorize?client_id={CLIENT}&response_type=code&redirect_uri={RETOUR}&scope={PORTEES}&state={etat}&code_challenge={}&code_challenge_method=S256", defi(&phrase)))?;
    let code = attendre(&ecoute, &etat, moi)?;
    let v = appel("/oauth2/token", None, Some(&format!("client_id={CLIENT}&grant_type=authorization_code&code={code}&redirect_uri={RETOUR}&code_verifier={phrase}")));
    garder(&v.as_ref().and_then(jeton_de).ok_or("Discord n'a pas accepté la connexion. Réessaie.")?)?;
    dire("discord : relié");
    Ok(())
}

#[tauri::command]
pub async fn console_discord_relier(app: tauri::AppHandle) -> Result<CompteDiscord, String> {
    let r = relier(|url| crate::applis::ouvrir_web(&app, url, false, false));
    // Un essai remplacé ne dit rien, et laisse le navigateur au suivant.
    if r.as_ref().is_err_and(|e| e.is_empty()) { return Err(String::new()); }
    crate::montrer_bientot(&app);
    r?;
    Ok(compte())
}

#[tauri::command]
pub async fn console_discord_compte() -> CompteDiscord { compte() }

fn compte() -> CompteDiscord {
    let non = CompteDiscord { connecte: false, pseudo: None, avatar: None, serveurs: vec![] };
    let Some(j) = jeton() else { return non };
    let Some(moi) = appel("/users/@me", Some(&j.acces), None) else { return CompteDiscord { connecte: true, ..non } };
    let id = moi["id"].as_str().filter(|i| i.chars().all(|c| c.is_ascii_digit()));
    let mut serveurs: Vec<Serveur> = appel("/users/@me/guilds?with_counts=true", Some(&j.acces), None).as_ref().and_then(|v| v.as_array()).into_iter().flatten()
        .filter_map(|g| Some(Serveur { id: g["id"].as_str()?.into(), nom: g["name"].as_str()?.into(), en_ligne: g["approximate_presence_count"].as_u64().unwrap_or(0) })).collect();
    serveurs.sort_by_key(|s| s.nom.to_lowercase());
    CompteDiscord {
        connecte: true,
        pseudo: moi["global_name"].as_str().or_else(|| moi["username"].as_str()).map(String::from),
        avatar: id.zip(moi["avatar"].as_str().filter(|a| sain(a))).map(|(i, a)| format!("https://cdn.discordapp.com/avatars/{i}/{a}.png?size=128")),
        serveurs,
    }
}

/// Ne plus être relié : Discord oublie le jeton, et ce PC aussi.
#[tauri::command]
pub async fn console_discord_delier() -> Result<(), String> { delier() }

fn delier() -> Result<(), String> {
    if let Some(j) = jeton() {
        let _ = appel("/oauth2/token/revoke", None, Some(&format!("client_id={CLIENT}&token={}&token_type_hint=refresh_token", j.suite)));
    }
    match fs::remove_file(chemin()) { Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()), _ => Ok(()) }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn pkce() {
        // L'exemple de la norme (RFC 7636, annexe B).
        assert_eq!(defi("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(base64url(b"a"), "YQ");
        assert_eq!(base64url(b"ab"), "YWI");
        let (a, b) = (hasard(48).unwrap(), hasard(48).unwrap());
        assert!(a.len() == 64 && sain(&a) && a != b);
    }

    #[test]
    fn retour_du_navigateur() {
        let code = |r: &str| lire_retour(r, "etat");
        assert_eq!(code("GET /callback?code=aB3-x&state=etat HTTP/1.1\r\n"), Reponse::Code("aB3-x".into()));
        assert_eq!(code("GET /callback?error=access_denied&state=etat HTTP/1.1"), Reponse::Refus);
        // Une page qui n'a pas notre numéro, un code piégé, l'icône du site.
        assert_eq!(code("GET /callback?code=aB3&state=autre HTTP/1.1"), Reponse::Autre);
        assert_eq!(code("GET /callback?code=a%22b&state=etat HTTP/1.1"), Reponse::Refus);
        assert_eq!(code("GET /favicon.ico HTTP/1.1"), Reponse::Autre);
        assert_eq!(code(""), Reponse::Autre);
    }

    #[test]
    fn jetons() {
        let v = serde_json::json!({ "access_token": "a.b", "refresh_token": "c-d", "expires_in": 604800 });
        assert!(jeton_de(&v).is_some_and(|j| j.acces == "a.b" && j.fin > maintenant() + 604000));
        assert!(jeton_de(&serde_json::json!({ "access_token": "a\"b", "refresh_token": "c", "expires_in": 1 })).is_none());
    }

    /// Avec le vrai Discord : HOME=<dossier vide> cargo test vrai_discord -- --ignored --nocapture
    /// Ouvrir l'adresse affichée, accepter. Ne montre aucun nom ; délie à la fin.
    #[test]
    #[ignore]
    fn vrai_discord() {
        relier(|url| { println!("OUVRIR {url}"); Ok(()) }).unwrap();
        let c = compte();
        println!("relié : {}, pseudo : {}, avatar : {}, serveurs : {}", c.connecte, c.pseudo.is_some(), c.avatar.is_some(), c.serveurs.len());
        // Le renouvellement aussi, sans clé secrète.
        let j = jeton().unwrap();
        garder(&Jeton { fin: 0, ..j.clone() }).unwrap();
        let n = jeton().expect("renouvelé");
        println!("renouvelé : {}", n.acces != j.acces);
        delier().unwrap();
        assert!(jeton().is_none());
        println!("délié, l'ancien jeton refusé : {}", appel("/users/@me", Some(&n.acces), None).is_none());
    }
}
