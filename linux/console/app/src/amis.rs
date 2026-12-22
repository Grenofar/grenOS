//! Les amis Steam : qui est là, à quoi il joue, lui écrire, en ajouter un.
//! Rien à régler : pas de clé, pas de compte à retaper.
//!
//! * QUI : Steam garde sur ce PC les amis du compte connecté
//!   (userdata/<compte>/config/localconfig.vdf). On lit cette liste-là.
//! * LEUR PRÉSENCE : la mini-fiche publique de Steam, celle qui s'affiche au
//!   survol d'un pseudo (steamcommunity.com/miniprofile/<compte>). Elle dit
//!   l'état, le jeu et l'image, sans connexion. Un ami qui cache son profil y
//!   paraît hors ligne, et un ami qui cache ses jeux y est seulement « en
//!   ligne » : c'est son choix.
//! * LUI ÉCRIRE, L'AJOUTER : les liens steam://friends/… de Steam, qui a déjà le
//!   compte de la personne.
//!
//! Rien n'est envoyé ailleurs qu'à Steam, et seulement quand la Console est à
//! l'écran. Une clé Web API donnée à une ancienne version sert encore.
//!
//! Epic : on voit si un compte est connecté (Heroic ou le lanceur d'Epic) ; la
//! présence des amis Epic passe par un protocole à part (XMPP), pas encore ici.

use crate::systeme::{dire, maison};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

#[derive(Serialize)]
pub struct Compte { plateforme: String, connecte: bool, message: Option<String> }

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Ami {
    id: String, pseudo: String, plateforme: String, etat: String,
    jeu: Option<String>, appid: Option<u32>, depuis: Option<u64>, avatar: Option<String>,
}

/// Le compte connecté : son code ami est ce qu'on donne pour être ajouté.
#[derive(Serialize)]
pub struct Moi { code: String, pseudo: String, avatar: Option<String> }

#[derive(Serialize)]
pub struct Amis { comptes: Vec<Compte>, amis: Vec<Ami>, moi: Option<Moi> }

/// Un SteamID64 de personne, c'est ce nombre plus le numéro du compte (le « code
/// ami » que Steam affiche).
const BASE: u64 = 76_561_197_960_265_728;

const RACINES: [&str; 3] = [".var/app/com.valvesoftware.Steam/.local/share/Steam", ".local/share/Steam", ".steam/steam"];

/// Le dossier de Steam et le SteamID64 du dernier compte connecté sur ce PC.
fn compte_steam() -> Option<(PathBuf, String)> {
    let m = maison();
    RACINES.iter().find_map(|r| {
        let racine = m.join(r);
        let texte = fs::read_to_string(racine.join("config/loginusers.vdf")).ok()?;
        compte_recent(&texte).map(|id| (racine, id))
    })
}

pub fn steamid() -> Option<String> { compte_steam().map(|(_, id)| id) }

/// "7656…" { … "MostRecent" "1" … }
fn compte_recent(texte: &str) -> Option<String> {
    let mut courant: Option<String> = None;
    for ligne in texte.lines().map(str::trim) {
        let l = ligne.trim_matches('"');
        if l.len() == 17 && l.chars().all(|c| c.is_ascii_digit()) { courant = Some(l.to_string()); }
        if ligne.starts_with("\"MostRecent\"") && ligne.ends_with("\"1\"") { return courant; }
    }
    courant
}

fn epic_connecte() -> bool {
    let m = maison();
    [".var/app/com.heroicgameslauncher.hgl/config/legendary/user.json", ".config/legendary/user.json",
     ".var/app/com.heroicgameslauncher.hgl/config/heroic/legendaryConfig/legendary/user.json", ".config/heroic/legendaryConfig/legendary/user.json"]
        .iter().any(|r| m.join(r).is_file())
        || m.join(".local/share/com.epicgames.eglv2").is_dir()
}

/// L'adresse (qui porte parfois une clé) passe par l'entrée de curl, pas par sa
/// ligne de commande : `ps` ne la montre pas aux autres comptes.
fn curl(arguments: &[&str], reglages: &str) -> Option<Vec<u8>> {
    let mut enfant = Command::new("curl").args(arguments).args(["--proto", "=https", "-K", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    enfant.stdin.take()?.write_all(reglages.as_bytes()).ok()?;
    Some(enfant.wait_with_output().ok()?.stdout)
}

fn api(url: &str) -> Option<serde_json::Value> {
    serde_json::from_slice(&curl(&["-fsSL", "--max-time", "10"], &format!("url = \"{url}\"\n"))?).ok()
}

// ------------------------------------------------- la liste, sur ce PC

/// Une ligne « "clé" "valeur" » ou « "clé" » d'un fichier VDF.
fn ligne_vdf(l: &str) -> Option<(&str, Option<&str>)> {
    let (cle, reste) = l.trim().strip_prefix('"')?.split_once('"')?;
    Some((cle, reste.trim().strip_prefix('"').and_then(|v| v.strip_suffix('"'))))
}

/// Les amis notés par Steam : (numéro de compte, dernier pseudo connu). Les
/// groupes y sont aussi, avec un numéro bien plus long : on les laisse.
fn amis_du_fichier(texte: &str) -> Vec<(u32, String)> {
    let mut amis: Vec<(u32, String)> = vec![];
    let (mut profondeur, mut dedans, mut cle, mut personne) = (0u32, None, "", false);
    for l in texte.lines() {
        match l.trim() {
            "{" => {
                profondeur += 1;
                if dedans.is_none() && profondeur == 2 && cle == "friends" { dedans = Some(profondeur); }
                else if dedans == Some(2) && profondeur == 3 {
                    let numero = cle.parse::<u32>();
                    personne = numero.is_ok();
                    if let Ok(n) = numero { amis.push((n, String::new())); }
                }
            }
            "}" => {
                if dedans == Some(profondeur) { break; }
                profondeur = profondeur.saturating_sub(1);
            }
            _ => if let Some((c, v)) = ligne_vdf(l) {
                cle = c;
                if let (Some(2), 3, "name", true, Some(v), Some(a)) = (dedans, profondeur, c, personne, v, amis.last_mut()) { a.1 = v.replace("\\\"", "\"").replace("\\\\", "\\"); }
            },
        }
    }
    amis
}

// ------------------------------------------- la présence, sans compte

#[derive(Clone, Debug, PartialEq, Default)]
struct Fiche { pseudo: String, etat: &'static str, jeu: Option<String>, appid: Option<u32>, avatar: Option<String> }

fn sans_entites(t: &str) -> String {
    t.replace("&quot;", "\"").replace("&#039;", "'").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&").trim().to_string()
}

/// Ce qui suit `debut`, jusqu'à `fin`.
fn entre<'a>(t: &'a str, debut: &str, fin: &str) -> Option<&'a str> {
    let r = &t[t.find(debut)? + debut.len()..];
    Some(&r[..r.find(fin)?])
}

/// Lire une mini-fiche de Steam. None : ce n'en est pas une.
fn lire_fiche(html: &str) -> Option<Fiche> {
    let persona = entre(html, "class=\"persona ", "</span>")?;
    let (genre, pseudo) = persona.split_once("\">")?;
    let jeu = entre(html, "miniprofile_game_name\">", "<").map(sans_entites).filter(|j| !j.is_empty());
    let etat = if genre.contains("in-game") || jeu.is_some() { "jeu" }
        else if genre.contains("offline") { "hors-ligne" }
        else if ["friend_status_away", "friend_status_snooze"].iter().any(|a| html.contains(a)) { "absent" }
        else { "en-ligne" };
    Some(Fiche {
        pseudo: sans_entites(pseudo), etat,
        appid: if jeu.is_some() { entre(html, "/apps/", "/").and_then(|a| a.parse().ok()) } else { None },
        jeu,
        avatar: entre(html, "playersection_avatar", "</div>").and_then(|d| entre(d, "src=\"", "\"")).filter(|u| image_steam(u)).map(String::from),
    })
}

/// Les images ne viennent que des serveurs de Steam (la page n'accepte qu'eux).
fn image_steam(url: &str) -> bool {
    url.strip_prefix("https://").and_then(|u| u.split('/').next()).is_some_and(|h| h.starts_with("avatars.") && h.ends_with(".steamstatic.com"))
}

/// Ce qu'on sait déjà de chacun, et depuis quand.
static CONNUES: LazyLock<Mutex<HashMap<u32, (Fiche, Instant)>>> = LazyLock::new(Default::default);
/// Steam a dit « trop de demandes » : on le laisse tranquille jusque-là.
static PAUSE: Mutex<Option<Instant>> = Mutex::new(None);
/// Pas plus de fiches à la fois. Avec plus d'amis que ça, ceux qui étaient là
/// passent d'abord, les autres à tour de rôle.
const D_UN_COUP: usize = 60;

/// Qui redemander : les présents, les inconnus, puis les plus anciennement vus.
fn a_demander(ids: &[u32], connues: &HashMap<u32, (Fiche, Instant)>) -> Vec<u32> {
    let mut l = ids.to_vec();
    l.sort_by_key(|i| match connues.get(i) {
        Some((f, _)) if f.etat != "hors-ligne" => (0, None),
        None => (1, None),
        Some((_, quand)) => (2, Some(*quand)),
    });
    l.truncate(D_UN_COUP);
    l
}

/// Demander des fiches à Steam, toutes en même temps. Rend `false` s'il n'a rien
/// répondu.
fn demander(ids: &[u32]) -> bool {
    if ids.is_empty() || PAUSE.lock().unwrap().is_some_and(|p| Instant::now() < p) { return true; }
    let dossier = std::env::temp_dir().join(format!("grenos-console-amis-{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    use std::os::unix::fs::DirBuilderExt;
    if fs::DirBuilder::new().mode(0o700).create(&dossier).is_err() { return false; }
    let reglages: String = ids.iter().map(|i| format!("url = \"https://steamcommunity.com/miniprofile/{i}?l=french\"\noutput = \"{}\"\n", dossier.join(i.to_string()).display())).collect();
    let codes = curl(&["-sS", "-Z", "--parallel-max", "12", "--connect-timeout", "5", "--max-time", "12", "-w", "%{http_code}\n"], &reglages).unwrap_or_default();
    if String::from_utf8_lossy(&codes).lines().any(|c| c.trim() == "429") {
        dire("amis : Steam demande de ralentir, pause de cinq minutes");
        *PAUSE.lock().unwrap() = Some(Instant::now() + Duration::from_secs(300));
    }
    let mut bien = false;
    for i in ids {
        if let Some(f) = fs::read_to_string(dossier.join(i.to_string())).ok().and_then(|h| lire_fiche(&h)) {
            CONNUES.lock().unwrap().insert(*i, (f, Instant::now()));
            bien = true;
        }
    }
    let _ = fs::remove_dir_all(&dossier);
    bien
}

fn ami(compte: u32, nom: &str, f: Option<&Fiche>) -> Ami {
    let f = f.cloned().unwrap_or_default();
    Ami {
        id: (BASE + compte as u64).to_string(),
        pseudo: if !f.pseudo.is_empty() { f.pseudo } else if nom.is_empty() { format!("Ami {compte}") } else { nom.into() },
        plateforme: "steam".into(), etat: if f.etat.is_empty() { "hors-ligne" } else { f.etat }.into(),
        jeu: f.jeu, appid: f.appid, depuis: None, avatar: f.avatar,
    }
}

/// Le compte, ses amis, et si Steam a répondu.
fn amis_sans_cle(racine: &Path, moi: u32) -> (Vec<Ami>, Option<Moi>, bool) {
    let texte = fs::read_to_string(racine.join(format!("userdata/{moi}/config/localconfig.vdf"))).unwrap_or_default();
    let liste = amis_du_fichier(&texte);
    let mut ids: Vec<u32> = liste.iter().map(|(i, _)| *i).filter(|i| *i != moi).collect();
    ids.dedup();
    let mut demande = a_demander(&ids, &CONNUES.lock().unwrap());
    if !CONNUES.lock().unwrap().contains_key(&moi) { demande.push(moi); }
    let bien = demander(&demande);
    let connues = CONNUES.lock().unwrap();
    let nom = |i: u32| liste.iter().find(|(x, _)| *x == i).map(|(_, n)| n.as_str()).unwrap_or("");
    let amis = ids.iter().map(|i| ami(*i, nom(*i), connues.get(i).map(|(f, _)| f))).collect();
    let m = ami(moi, nom(moi), connues.get(&moi).map(|(f, _)| f));
    (amis, Some(Moi { code: moi.to_string(), pseudo: m.pseudo, avatar: m.avatar }), bien)
}

/// Avec une clé Web API donnée à une version d'avant la 0.8.
fn amis_avec_cle(cle: &str, id: &str) -> Option<Vec<Ami>> {
    let liste = api(&format!("https://api.steampowered.com/ISteamUser/GetFriendList/v1/?key={cle}&steamid={id}&relationship=friend"))?;
    let ids: Vec<String> = liste["friendslist"]["friends"].as_array()?.iter()
        .filter_map(|a| a["steamid"].as_str().map(String::from)).collect();
    let maintenant = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut amis = vec![];
    for paquet in ids.chunks(100) {
        let v = api(&format!("https://api.steampowered.com/ISteamUser/GetPlayerSummaries/v2/?key={cle}&steamids={}", paquet.join(",")))?;
        for j in v["response"]["players"].as_array().into_iter().flatten() {
            let etat_steam = j["personastate"].as_u64().unwrap_or(0);
            let jeu = j["gameextrainfo"].as_str().map(String::from);
            let etat = if jeu.is_some() { "jeu" } else { match etat_steam { 0 => "hors-ligne", 3 | 4 => "absent", _ => "en-ligne" } };
            let depuis = j["lastlogoff"].as_u64().filter(|_| etat == "hors-ligne").map(|t| maintenant.saturating_sub(t) / 60);
            amis.push(Ami {
                id: j["steamid"].as_str().unwrap_or("").into(),
                pseudo: j["personaname"].as_str().unwrap_or("?").into(),
                plateforme: "steam".into(), etat: etat.into(), jeu,
                appid: j["gameid"].as_str().and_then(|g| g.parse().ok()), depuis,
                avatar: j["avatarmedium"].as_str().filter(|u| image_steam(u)).map(String::from),
            });
        }
    }
    Some(amis)
}

#[tauri::command]
pub async fn console_amis() -> Amis {
    let steam = |connecte, message: Option<&str>| Compte { plateforme: "steam".into(), connecte, message: message.map(String::from) };
    let epic = Compte { plateforme: "epic".into(), connecte: epic_connecte(), message: Some("Les amis Epic ne sont pas encore dans la Console.".into()) };
    let Some((racine, id)) = compte_steam() else {
        let message = if crate::applis::steam_installe() { "Connecte-toi une fois dans Steam : tes amis arrivent ici tout seuls." } else { "Installe Steam, connecte-toi une fois : tes amis arrivent ici tout seuls." };
        return Amis { comptes: vec![steam(false, Some(message)), epic], amis: vec![], moi: None };
    };
    let moi = id.parse::<u64>().ok().and_then(|i| i.checked_sub(BASE)).and_then(|c| u32::try_from(c).ok()).unwrap_or(0);
    let (mut amis, fiche, bien) = amis_sans_cle(&racine, moi);
    let cle = fs::read_to_string(maison().join(".config/grenos-console/steam-cle")).ok().map(|c| c.trim().to_string()).filter(|c| !c.is_empty());
    if let Some(a) = cle.and_then(|c| amis_avec_cle(&c, &id)) { amis = a; }
    Amis { comptes: vec![steam(true, (!bien).then_some("Steam ne répond pas : la liste est là, pas leur présence.")), epic], amis, moi: fiche }
}

// --------------------------------------------- écrire, ajouter un ami

fn ami_sain(id: &str) -> Result<&str, String> {
    (id.len() == 17 && id.parse::<u64>().is_ok_and(|n| n > BASE)).then_some(id).ok_or_else(|| "identifiant Steam refusé".into())
}

/// Ouvrir la discussion Steam avec cet ami : sa fenêtre en haut, le petit
/// clavier déjà ouvert dessous (suivi.rs).
#[tauri::command]
pub fn console_ami_ecrire(app: tauri::AppHandle, id: String, pseudo: String) -> Result<(), String> {
    let id = ami_sain(&id)?;
    if !crate::applis::steam_installe() { return Err("Steam n'est pas installé.".into()); }
    crate::suivi::attendre_discussion(&app, &pseudo);
    crate::applis::ouvrir_steam(&[&format!("steam://friends/message/{id}")])
}

/// Le compte désigné par un code ami, un SteamID64 ou l'adresse d'un profil.
fn compte_de(texte: &str) -> Option<u32> {
    let t: String = texte.trim().trim_end_matches('/').rsplit('/').next()?.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    let n: u64 = t.parse().ok()?;
    u32::try_from(if n > BASE { n - BASE } else { n }).ok().filter(|c| *c > 0)
}

/// À qui est ce code ? On montre son pseudo et son image avant de l'ajouter.
#[tauri::command]
pub async fn console_ami_chercher(code: String) -> Result<Ami, String> {
    let compte = compte_de(&code).ok_or("Un code ami, ce sont des chiffres : il est dans Steam, Amis → Ajouter un ami.")?;
    if steamid().is_some_and(|i| i == (BASE + compte as u64).to_string()) { return Err("C'est ton propre code : donne-le à tes amis.".into()); }
    if !demander(&[compte]) { return Err("Steam ne répond pas. Réessaie dans un instant.".into()); }
    let connues = CONNUES.lock().unwrap();
    match connues.get(&compte) {
        Some((f, _)) if !f.pseudo.is_empty() => Ok(ami(compte, "", Some(f))),
        _ => Err("Aucun compte Steam n'a ce code. Vérifie les chiffres.".into()),
    }
}

/// Steam envoie l'invitation : il a déjà le compte de la personne.
#[tauri::command]
pub fn console_ami_ajouter(id: String) -> Result<(), String> {
    crate::applis::ouvrir_steam(&[&format!("steam://friends/add/{}", ami_sain(&id)?)])
}

// ------------------------------------------------------------- Discord
//
// Le « widget » d'un serveur Discord : qui est en ligne, à quoi on joue, qui
// est dans quel salon vocal. Public, sans compte ni jeton : le serveur doit
// seulement avoir activé son widget (Paramètres du serveur → Widget). Son
// identifiant est gardé dans ~/.config/grenos-console/discord-serveur.

fn chemin_discord() -> PathBuf {
    maison().join(".config/grenos-console/discord-serveur")
}

#[derive(Serialize)]
pub struct MembreDiscord { pseudo: String, statut: String, jeu: Option<String>, salon: Option<String> }

#[derive(Serialize)]
pub struct Discord { serveur: Option<String>, nom: Option<String>, en_ligne: u64, membres: Vec<MembreDiscord>, message: Option<String> }

#[tauri::command]
pub async fn console_discord() -> Discord {
    let Some(id) = fs::read_to_string(chemin_discord()).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) else {
        return Discord { serveur: None, nom: None, en_ligne: 0, membres: vec![], message: Some("Choisis ton serveur Discord dans Réglages → Amis et comptes.".into()) };
    };
    let Some(v) = api(&format!("https://discord.com/api/guilds/{id}/widget.json")) else {
        return Discord { serveur: Some(id), nom: None, en_ligne: 0, membres: vec![], message: Some("Discord ne répond pas, ou le widget de ce serveur est désactivé.".into()) };
    };
    let salons: std::collections::HashMap<String, String> = v["channels"].as_array().into_iter().flatten()
        .filter_map(|c| Some((c["id"].as_str()?.to_string(), c["name"].as_str()?.to_string()))).collect();
    let membres = v["members"].as_array().into_iter().flatten().map(|m| MembreDiscord {
        pseudo: m["username"].as_str().unwrap_or("?").into(),
        statut: m["status"].as_str().unwrap_or("online").into(),
        jeu: m["game"]["name"].as_str().map(String::from),
        salon: m["channel_id"].as_str().and_then(|c| salons.get(c).cloned()),
    }).collect();
    Discord { serveur: Some(id), nom: v["name"].as_str().map(String::from), en_ligne: v["presence_count"].as_u64().unwrap_or(0), membres, message: None }
}

/// Garder l'identifiant du serveur Discord (17 à 20 chiffres).
#[tauri::command]
pub fn console_discord_serveur(id: String) -> Result<(), String> {
    let id = id.trim();
    if !(17..=20).contains(&id.len()) || !id.chars().all(|c| c.is_ascii_digit()) {
        return Err("Un identifiant de serveur Discord fait 17 à 20 chiffres (clic droit sur le serveur → Copier l'identifiant).".into());
    }
    let chemin = chemin_discord();
    fs::create_dir_all(chemin.parent().unwrap()).map_err(|e| e.to_string())?;
    fs::write(&chemin, id).map_err(|e| e.to_string())
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn la_liste_de_steam() {
        let t = concat!("\"UserLocalConfigStore\"\n{\n\t\"Software\"\n\t{\n\t\t\"friends\"\n\t\t{\n\t\t\t\"9\"\n\t\t\t{\n\t\t\t\t\"name\"\t\t\"piège\"\n\t\t\t}\n\t\t}\n\t}\n",
            "\t\"friends\"\n\t{\n\t\t\"1001\"\n\t\t{\n\t\t\t\"NameHistory\"\n\t\t\t{\n\t\t\t\t\"0\"\t\t\"Ancien\"\n\t\t\t}\n\t\t\t\"name\"\t\t\"Nova \\\"Fox\\\"\"\n\t\t}\n",
            "\t\t\"103582791429521408\"\n\t\t{\n\t\t\t\"name\"\t\t\"Un groupe\"\n\t\t}\n\t\t\"PersonaName\"\t\t\"lea\"\n\t\t\"1002\"\n\t\t{\n\t\t\t\"avatar\"\t\t\"ab\"\n\t\t}\n\t}\n\t\"autre\"\n\t{\n\t\t\"5\"\n\t\t{\n\t\t}\n\t}\n}\n");
        assert_eq!(amis_du_fichier(t), vec![(1001, "Nova \"Fox\"".to_string()), (1002, String::new())]);
        assert!(amis_du_fichier("").is_empty());
        assert_eq!(compte_recent("\"users\"\n{\n\"76561197960265729\"\n{\n\"MostRecent\"\t\"0\"\n}\n\"76561197960265730\"\n{\n\"MostRecent\"\t\"1\"\n}\n}").as_deref(), Some("76561197960265730"));
    }

    #[test]
    fn la_mini_fiche() {
        let page = |genre: &str, corps: &str| format!("<div class=\"playersection_avatar border_color_{genre}\">\n<img src=\"https://avatars.akamai.steamstatic.com/ab_medium.jpg\" srcset=\"x\"></div><span class=\"persona {genre}\">Nova &amp; Fox</span>{corps}");
        let f = lire_fiche(&page("in-game", "<img class=\"game_logo\" src=\"https://cdn.akamai.steamstatic.com/steam/apps/252950/capsule.jpg\"><span class=\"miniprofile_game_name\">Rocket League</span>")).unwrap();
        assert_eq!((f.pseudo.as_str(), f.etat, f.jeu.as_deref(), f.appid), ("Nova & Fox", "jeu", Some("Rocket League"), Some(252950)));
        assert_eq!(f.avatar.as_deref(), Some("https://avatars.akamai.steamstatic.com/ab_medium.jpg"));
        assert_eq!(lire_fiche(&page("online", "<span class=\"friend_status_online\">En ligne</span>")).unwrap().etat, "en-ligne");
        assert_eq!(lire_fiche(&page("offline", "")).unwrap().etat, "hors-ligne");
        assert!(lire_fiche("<html>erreur</html>").is_none());
        assert!(image_steam("https://avatars.steamstatic.com/a.jpg") && !image_steam("https://exemple.fr/avatars.steamstatic.com") && !image_steam("http://avatars.steamstatic.com/a"));
    }

    #[test]
    fn les_presents_d_abord() {
        let t = Instant::now();
        let fiche = |etat| Fiche { etat, ..Default::default() };
        let connues = HashMap::from([(1, (fiche("hors-ligne"), t)), (2, (fiche("jeu"), t)), (4, (fiche("hors-ligne"), t - Duration::from_secs(60)))]);
        assert_eq!(a_demander(&[1, 2, 3, 4], &connues), [2, 3, 4, 1]);
        assert_eq!(a_demander(&(0..500).collect::<Vec<_>>(), &HashMap::new()).len(), D_UN_COUP);
    }

    #[test]
    fn codes_ami() {
        assert_eq!(compte_de(" 123 456 789 "), Some(123456789));
        assert_eq!(compte_de("76561197960265738"), Some(10));
        assert_eq!(compte_de("https://steamcommunity.com/profiles/76561197960265738/"), Some(10));
        assert_eq!(compte_de("https://steamcommunity.com/id/lea"), None);
        assert_eq!(compte_de("99999999999"), None);
        assert!(ami_sain("76561197960265738").is_ok() && ami_sain("7656119796026573;").is_err() && ami_sain("12").is_err());
    }

    /// Avec le vrai Steam de ce PC (`cargo test -- --ignored`). Ne montre que des
    /// nombres : ni pseudo, ni compte.
    #[test]
    #[ignore]
    fn steam_en_vrai() {
        let debut = Instant::now();
        let a = tauri::async_runtime::block_on(console_amis());
        let la = a.amis.iter().filter(|x| x.etat != "hors-ligne").count();
        println!("{} amis, {la} présents, {} avec leur image, en {} ms", a.amis.len(), a.amis.iter().filter(|x| x.avatar.is_some()).count(), debut.elapsed().as_millis());
        assert!(a.moi.is_some() && a.comptes[0].connecte && a.comptes[0].message.is_none());
    }
}
