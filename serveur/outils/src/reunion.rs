//! Le stockage commun, côté PC qui gère : installer Garage sur les serveurs
//! choisis, les réunir, en ajouter, en retirer. Tout part d'ici ; les serveurs
//! ne font qu'obéir (garage.rs).

use crate::appairage::hexa;
use crate::gestion::{self, Lien, Liens, Serveur};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Un serveur qu'on veut réunir : son adresse pour les autres (la sienne sur le
/// réseau, si on ne la dit pas), et la place qu'il donne, en octets.
pub struct Voulu {
    pub serveur: Serveur,
    pub adresse: Option<String>,
    pub place: Option<u64>,
}

/// Ce qu'on raconte pendant le travail : (serveur, phrase).
pub type Dire<'a> = &'a (dyn Fn(&str, &str) + Sync);

struct Membre {
    serveur: Serveur,
    lien: Arc<Lien>,
    etat: Value,
}

fn commun(l: &Lien, action: &str, mut v: Value) -> Result<Value, String> {
    v["action"] = json!(action);
    l.demander("commun", v)
}

/// Demande à chacun où il en est, tous en même temps.
fn sonder(liens: &Liens) -> Vec<(Serveur, Result<(Arc<Lien>, Value), String>)> {
    std::thread::scope(|t| {
        let fils: Vec<_> = gestion::liste().into_iter().map(|s| t.spawn(move || {
            let r = liens.vers(&s.id).and_then(|l| commun(&l, "etat", json!({})).map(|e| (l, e)));
            (s, r)
        })).collect();
        fils.into_iter().filter_map(|f| f.join().ok()).collect()
    })
}

fn membres(liens: &Liens) -> Vec<Membre> {
    sonder(liens).into_iter().filter_map(|(serveur, r)| r.ok().filter(|(_, e)| e["reuni"] == true).map(|(lien, etat)| Membre { serveur, lien, etat })).collect()
}

/// Un serveur du groupe qui répond, par lequel passer. Le plus en forme d'abord.
fn entree(m: &[Membre]) -> Result<&Membre, String> {
    m.iter().max_by_key(|m| match m.etat["sante"]["etat"].as_str() { Some("healthy") => 2, Some("degraded") => 1, _ => 0 })
        .ok_or("Aucun serveur du stockage commun ne répond.".into())
}

/// Le serveur par lequel lire et écrire les fichiers.
pub fn porte(liens: &Liens) -> Result<Serveur, String> {
    entree(&membres(liens)).map(|m| m.serveur.clone())
}

/// Tout ce que la page montre.
pub fn vue(liens: &Liens) -> Value {
    let tous = sonder(liens);
    let serveurs: Vec<Value> = tous.iter().map(|(s, r)| match r {
        Ok((_, e)) => json!({"id": s.id, "nom": s.nom, "possible": e["possible"], "raison": e["raison"], "libre": e["libre"], "adresses": e["adresses"], "membre": e["reuni"], "noeud": e["id"]}),
        Err(e) => json!({"id": s.id, "nom": s.nom, "possible": false, "raison": e, "membre": false, "muet": true}),
    }).collect();
    let m: Vec<Membre> = tous.into_iter().filter_map(|(serveur, r)| r.ok().filter(|(_, e)| e["reuni"] == true).map(|(lien, etat)| Membre { serveur, lien, etat })).collect();
    let groupe = entree(&m).ok().map(|x| {
        let mut e = x.etat.clone();
        e["entree"] = json!(x.serveur.id);
        e["portes"] = m.iter().map(|x| json!({"nom": x.serveur.nom, "url": format!("http://{}:{}", x.etat["adresse"].as_str().unwrap_or(""), x.etat["port"])})).collect();
        e
    });
    json!({"serveurs": serveurs, "commun": groupe})
}

/// L'adresse de ce serveur pour les autres : sur le même réseau qu'eux si
/// possible (un serveur en a parfois plusieurs).
fn adresse(v: &Voulu, etat: &Value, voisins: &[String]) -> Result<String, String> {
    if let Some(a) = v.adresse.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        return Ok(a.into());
    }
    let siennes: Vec<&str> = etat["adresses"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let debut = |a: &str| a.rsplit_once('.').map(|x| x.0.to_string()).unwrap_or_default();
    siennes.iter().find(|a| voisins.iter().any(|v| debut(v) == debut(a))).or(siennes.first()).map(|a| a.to_string())
        .ok_or_else(|| format!("« {} » n'a pas d'adresse sur le réseau.", v.serveur.nom))
}

/// La place donnée : ce qu'on a dit, ou la moitié de ce qui est libre.
fn place(v: &Voulu, etat: &Value) -> Result<u64, String> {
    let libre = etat["libre"].as_u64().unwrap_or(0);
    let p = v.place.unwrap_or(libre / 2);
    if p < 1_000_000_000 {
        return Err(format!("« {} » doit donner au moins 1 Go.", v.serveur.nom));
    }
    if p > libre {
        return Err(format!("« {} » n'a que {} Go de libre.", v.serveur.nom, libre / 1_000_000_000));
    }
    Ok(p)
}

/// Garage installé et réglé sur un serveur. Rend son identité.
fn preparer(v: &Voulu, l: &Lien, etat: &Value, secret: &str, copies: u64, adresse: &str, dire: Dire) -> Result<Value, String> {
    let nom = &v.serveur.nom;
    if etat["installe"] != true {
        dire(nom, "installation de Garage");
        let sortie = std::sync::Mutex::new(String::new());
        let (code, _) = l.suivre("commun_installer", json!({}), |_| {}, |t| sortie.lock().unwrap_or_else(|e| e.into_inner()).push_str(t))?;
        if code != 0 {
            let s = sortie.into_inner().unwrap_or_default();
            return Err(format!("« {nom} » n'a pas pu installer Garage. {}", s.lines().rfind(|l| l.starts_with("E:")).unwrap_or("Son dépôt répond-il ?")));
        }
    }
    dire(nom, "réglages et démarrage");
    let r = commun(l, "preparer", json!({"secret": secret, "copies": copies, "adresse": adresse})).map_err(|e| format!("« {nom} » : {e}"))?;
    Ok(json!({"id": r["id"], "nom": nom, "capacite": place(v, etat)?}))
}

pub fn creer(liens: &Liens, voulus: &[Voulu], copies: u64, dire: Dire) -> Result<(), String> {
    if voulus.len() < 2 {
        return Err("Il faut au moins deux serveurs.".into());
    }
    if !(1..=3).contains(&copies) || copies as usize > voulus.len() {
        return Err("Il ne peut pas y avoir plus de copies que de serveurs.".into());
    }
    let tous = sonder(liens);
    if let Some((s, _)) = tous.iter().find(|(_, r)| r.as_ref().is_ok_and(|(_, e)| e["reuni"] == true)) {
        return Err(format!("« {} » fait déjà partie d'un stockage commun : ajoute plutôt un serveur.", s.nom));
    }
    let mut prets = Vec::new();
    for v in voulus {
        let (_, r) = tous.iter().find(|(s, _)| s.id == v.serveur.id).ok_or("serveur inconnu")?;
        let (l, e) = r.as_ref().map_err(|e| format!("« {} » : {e}", v.serveur.nom))?;
        if e["possible"] != true {
            return Err(format!("« {} » : {}", v.serveur.nom, e["raison"].as_str().unwrap_or("impossible")));
        }
        place(v, e)?;
        prets.push((v, l.clone(), e.clone()));
    }
    let premieres: Vec<String> = prets[0].2["adresses"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect();
    let secret = hexa(&crate::appairage::hasard::<32>());
    let r = (|| {
        let noeuds: Vec<Value> = std::thread::scope(|t| {
            let fils: Vec<_> = prets.iter().map(|(v, l, e)| {
                let (secret, premieres) = (&secret, &premieres);
                t.spawn(move || preparer(v, l, e, secret, copies, &adresse(v, e, premieres)?, dire))
            }).collect();
            fils.into_iter().map(|f| f.join().unwrap_or(Err("interrompu".into()))).collect::<Result<_, _>>()
        })?;
        dire("", "les serveurs se présentent, et se partagent la place");
        prets.iter().try_for_each(|(_, l, _)| commun(l, "connaitre", json!({"noeuds": noeuds})).map(|_| ()))?;
        let cle = commun(&prets[0].1, "reunir", json!({"noeuds": noeuds}))?;
        prets.iter().try_for_each(|(_, l, _)| commun(l, "cle", cle.clone()).map(|_| ()))
    })();
    if r.is_err() {
        // Rien à moitié : on rend chaque serveur comme il était.
        prets.iter().for_each(|(_, l, _)| { let _ = commun(l, "quitter", json!({})); });
    }
    r
}

pub fn ajouter(liens: &Liens, v: &Voulu, dire: Dire) -> Result<(), String> {
    let m = membres(liens);
    let e = entree(&m)?;
    if m.iter().any(|x| x.serveur.id == v.serveur.id) {
        return Err(format!("« {} » en fait déjà partie.", v.serveur.nom));
    }
    let l = liens.vers(&v.serveur.id)?;
    let etat = commun(&l, "etat", json!({}))?;
    if etat["possible"] != true {
        return Err(etat["raison"].as_str().unwrap_or("impossible").into());
    }
    place(v, &etat)?;
    let reglages = commun(&e.lien, "secret", json!({}))?;
    let voisins: Vec<String> = m.iter().filter_map(|x| x.etat["adresse"].as_str().map(String::from)).collect();
    let r = (|| {
        let n = preparer(v, &l, &etat, reglages["secret"].as_str().unwrap_or(""), e.etat["copies"].as_u64().unwrap_or(0), &adresse(v, &etat, &voisins)?, dire)?;
        dire("", "les serveurs se partagent les fichiers");
        m.iter().try_for_each(|x| commun(&x.lien, "connaitre", json!({"noeuds": [n]})).map(|_| ()))?;
        commun(&e.lien, "reunir", json!({"noeuds": [n]}))?;
        commun(&l, "cle", reglages["cle"].clone()).map(|_| ())
    })();
    if r.is_err() {
        let _ = commun(&l, "quitter", json!({}));
    }
    r
}

/// Combien de morceaux du serveur qui part n'ont pas encore assez de copies chez
/// ceux qui restent ? None : il y en a trop pour les compter. Un morceau qui
/// n'est plus à personne (un fichier effacé il y a peu) manquera toujours :
/// `calme` finit alors par décider.
fn manquants(lui: &Lien, autres: &[&Membre], copies: usize) -> Result<Option<usize>, String> {
    let Some(tous) = commun(lui, "tous", json!({}))?.as_array().cloned() else { return Ok(None) };
    let mut manque = 0;
    for paquet in tous.chunks(4000) {
        let mut n = vec![0usize; paquet.len()];
        for a in autres {
            let p = commun(&a.lien, "presents", json!({"blocs": paquet}))?;
            p.as_str().unwrap_or("").bytes().enumerate().filter(|x| x.1 == b'1').for_each(|(i, _)| if let Some(c) = n.get_mut(i) { *c += 1 });
        }
        manque += n.iter().filter(|c| **c < copies).count();
    }
    Ok(Some(manque))
}

/// Plus un morceau en attente chez ceux qui restent, ni chez celui qui part
/// quand il n'y a qu'une copie de chaque fichier.
fn calme(etat: &Value, part: &str, copies: u64) -> bool {
    etat["serveurs"].as_array().into_iter().flatten().filter(|x| x["id"] != part || (copies == 1 && x["vivant"] == true)).all(|x| x["reste"] == 0)
}

/// Retire un serveur, par son identité dans Garage. Vivant, il rend d'abord ses
/// morceaux aux autres ; mort, les autres refont les copies manquantes.
pub fn retirer(liens: &Liens, noeud: &str, dire: Dire) -> Result<(), String> {
    let m = membres(liens);
    let lui = m.iter().find(|x| x.etat["id"] == noeud);
    let autres: Vec<&Membre> = m.iter().filter(|x| x.etat["id"] != noeud).collect();
    let e = autres.iter().max_by_key(|x| x.etat["sante"]["etat"] == "healthy").ok_or("Aucun autre serveur du stockage commun ne répond.")?;
    let reste = e.etat["serveurs"].as_array().map(|v| v.iter().filter(|s| s["id"] != noeud && s["part"] != true).count()).unwrap_or(0);
    let copies = e.etat["copies"].as_u64().unwrap_or(1);
    if (reste as u64) < copies {
        return Err(format!("Il resterait {reste} serveur(s) pour {copies} copies : ajoute d'abord un autre serveur, ou défais le stockage commun."));
    }
    let nom = lui.map(|x| x.serveur.nom.clone()).unwrap_or_default();
    dire(&nom, if lui.is_some() { "il rend ses fichiers aux autres" } else { "il ne répond pas : les autres refont ses copies" });
    // Dans le plan : ni parti, ni en train de partir.
    let en_place = |s: &Value| s["serveurs"].as_array().into_iter().flatten().any(|x| x["id"] == noeud && x["part"] != true);
    if let Err(x) = commun(&e.lien, "retirer", json!({"noeud": noeud})) {
        if commun(&e.lien, "etat", json!({})).is_ok_and(|s| en_place(&s)) {
            return Err(x);
        }
    }
    // Rien n'est effacé chez lui avant que les autres aient TOUT. Que Garage se
    // dise en bonne santé ne suffit pas : il attend une minute avant de
    // déplacer les morceaux.
    let (debut, mut mort, mut entendu) = (Instant::now(), false, Instant::now());
    loop {
        std::thread::sleep(Duration::from_secs(4));
        if debut.elapsed() > Duration::from_secs(12 * 3600) {
            return Err("Le déménagement est très long : laisse les serveurs allumés, puis réessaie.".into());
        }
        // Quand un serveur meurt, les autres peuvent se taire une minute ou deux.
        let s = match liens.vers(&e.serveur.id).and_then(|l| commun(&l, "etat", json!({}))) {
            Ok(s) => s,
            Err(x) if entendu.elapsed() > Duration::from_secs(600) => return Err(x),
            Err(_) => continue,
        };
        entendu = Instant::now();
        if en_place(&s) {
            let _ = liens.vers(&e.serveur.id).and_then(|l| commun(&l, "retirer", json!({"noeud": noeud})));
            continue;
        }
        // Mort avant, ou en plein départ : sans ça, les autres attendraient sa
        // réponse pour toujours.
        if s["serveurs"].as_array().into_iter().flatten().any(|x| x["id"] == noeud && x["vivant"] == false) {
            if lui.is_some() && copies == 1 {
                dire(&nom, "il s'est éteint avant d'avoir tout rendu : rallume-le, lui seul a ces fichiers");
                continue;
            }
            if lui.is_some() && !mort {
                dire(&nom, "il s'est éteint : les autres refont ses copies");
            }
            mort = true;
            let _ = liens.vers(&e.serveur.id).and_then(|l| commun(&l, "oublier", json!({"noeud": noeud})));
            continue;
        }
        if s["demenage"] == true || s["sante"]["etat"] != "healthy" {
            continue;
        }
        if mort {
            return Ok(());
        }
        // Une réponse qui manque n'est jamais un « il n'y a plus rien ».
        let manque = lui.and_then(|x| manquants(&*liens.vers(&x.serveur.id).ok()?, &autres, copies as usize).ok()?);
        if manque == Some(0) || calme(&s, noeud, copies) {
            break;
        }
        if let Some(m) = manque {
            dire(&nom, &format!("il rend ses fichiers aux autres : encore {m} morceaux"));
        }
    }
    if let Some(x) = lui {
        commun(&*liens.vers(&x.serveur.id)?, "quitter", json!({}))?;
    }
    Ok(())
}

/// Plus de stockage commun : tout ce qu'il contenait est effacé partout.
pub fn defaire(liens: &Liens, dire: Dire) -> Result<(), String> {
    let m = membres(liens);
    entree(&m)?;
    m.iter().try_for_each(|x| {
        dire(&x.serveur.nom, "arrêt et ménage");
        commun(&x.lien, "quitter", json!({})).map(|_| ())
    })
}

/// Sur quels serveurs sont les morceaux de ce fichier ?
pub fn ou(liens: &Liens, chemin: &str) -> Result<Value, String> {
    let m = membres(liens);
    let r = commun(&entree(&m)?.lien, "ou", json!({"chemin": chemin}))?;
    let total = r["blocs"].as_array().map_or(0, Vec::len);
    let sur: Vec<Value> = std::thread::scope(|t| {
        let fils: Vec<_> = m.iter().map(|x| {
            let blocs = &r["blocs"];
            t.spawn(move || json!({"nom": x.serveur.nom, "morceaux": commun(&x.lien, "morceaux", json!({"blocs": blocs})).unwrap_or(json!(null))}))
        }).collect();
        fils.into_iter().filter_map(|f| f.join().ok()).collect()
    });
    Ok(json!({"morceaux": total, "sur": sur}))
}

#[cfg(test)]
mod essais {
    use super::*;

    fn voulu(adresse: Option<&str>, place: Option<u64>) -> Voulu {
        let serveur = serde_json::from_str(r#"{"id":"s1","nom":"nas","adresse":"127.0.0.1","port":22,"utilisateur":"root","cle_hote":"","commande":"grenserveur","systeme":"linux"}"#).unwrap();
        Voulu { serveur, adresse: adresse.map(String::from), place }
    }

    #[test]
    fn l_adresse_pour_les_autres() {
        let e = json!({"adresses": ["10.0.2.15", "192.168.1.21"]});
        let voisins = ["192.168.1.20".to_string()];
        assert_eq!(adresse(&voulu(None, None), &e, &voisins).unwrap(), "192.168.1.21");
        assert_eq!(adresse(&voulu(None, None), &e, &[]).unwrap(), "10.0.2.15");
        assert_eq!(adresse(&voulu(Some("172.16.0.9"), None), &e, &voisins).unwrap(), "172.16.0.9");
        assert!(adresse(&voulu(None, None), &json!({"adresses": []}), &voisins).is_err());
    }

    #[test]
    fn la_place_donnee() {
        let e = json!({"libre": 40_000_000_000u64});
        assert_eq!(place(&voulu(None, None), &e).unwrap(), 20_000_000_000);
        assert!(place(&voulu(None, Some(50_000_000_000)), &e).is_err() && place(&voulu(None, Some(5)), &e).is_err());
    }
}
