//! grenos-trousseau — un seul trousseau, celui qu'ouvre la connexion
//! (9 décembre ; en Rust le même jour).
//!
//! LE DÉFAUT. Le mot de passe tapé à l'écran de connexion ouvre le trousseau
//! « login » (pam_gnome_keyring). Sur une machine où ce module manquait, la
//! première application qui a rangé un secret a fait créer un AUTRE
//! trousseau (« Default_Keyring »), avec son propre mot de passe, que
//! personne n'ouvre à la connexion : une fenêtre le redemande à chaque
//! démarrage, et si elle n'aboutit pas, un navigateur perd la clé de ses
//! cookies. Grenofar a perdu ses comptes Google le 8 décembre de cette façon.
//!
//! LE REMÈDE. Attendre que l'ancien trousseau soit ouvert (par la fenêtre
//! habituelle, une dernière fois), copier chacun de ses secrets dans
//! « login », VÉRIFIER chaque copie, puis seulement faire de « login » le
//! trousseau par défaut et vider l'ancien. Son fichier est gardé à côté
//! (`.keyring.avant-login`).
//!
//! Il ne fait rien si « login » n'existe pas ou est fermé, si le défaut est
//! déjà « login », ou si une seule copie ne relit pas le même secret. Aucun
//! secret n'est écrit ailleurs que dans le trousseau, ni dans le journal.

use std::collections::HashMap;
use zbus::blocking::Connection;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const NOM: &str = "org.freedesktop.secrets";
const RACINE: &str = "/org/freedesktop/secrets";
const SERVICE: &str = "org.freedesktop.Secret.Service";
const COLLECTION: &str = "org.freedesktop.Secret.Collection";
const ELEMENT: &str = "org.freedesktop.Secret.Item";
const LOGIN: &str = "/org/freedesktop/secrets/collection/login";
const RIEN: &str = "/";

type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

pub fn dire(texte: &str) {
    let ok = std::process::Command::new("grenos-dire").arg(format!("trousseau : {texte}")).status().is_ok_and(|s| s.success());
    if !ok {
        eprintln!("trousseau : {texte}");
    }
}

fn erreur(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn appeler<B, R>(c: &Connection, chemin: &str, interface: &str, methode: &str, corps: &B) -> Result<R, String>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
    R: for<'d> serde::Deserialize<'d> + zbus::zvariant::Type,
{
    let m = c.call_method(Some(NOM), chemin, Some(interface), methode, corps).map_err(erreur)?;
    m.body().deserialize::<R>().map_err(erreur)
}

fn propriete(c: &Connection, chemin: &str, interface: &str, nom: &str) -> Result<OwnedValue, String> {
    appeler::<_, OwnedValue>(c, chemin, "org.freedesktop.DBus.Properties", "Get", &(interface, nom))
}

fn ferme(c: &Connection, chemin: &str) -> Result<bool, String> {
    bool::try_from(propriete(c, chemin, COLLECTION, "Locked")?).map_err(erreur)
}

fn chemins(v: OwnedValue) -> Result<Vec<OwnedObjectPath>, String> {
    Vec::<OwnedObjectPath>::try_from(v).map_err(erreur)
}

fn secret(c: &Connection, session: &OwnedObjectPath, element: &OwnedObjectPath) -> Result<Secret, String> {
    appeler::<_, (Secret,)>(c, element.as_str(), ELEMENT, "GetSecret", &(session,)).map(|r| r.0)
}

/// Copie chaque secret de `ancien` dans login. Le nombre copié, ou None si
/// une seule copie ne se relit pas à l'identique.
fn copier(c: &Connection, session: &OwnedObjectPath, ancien: &str) -> Result<Option<usize>, String> {
    let elements = chemins(propriete(c, ancien, COLLECTION, "Items")?)?;
    for element in &elements {
        let etiquette = String::try_from(propriete(c, element.as_str(), ELEMENT, "Label")?).map_err(erreur)?;
        let attributs = HashMap::<String, String>::try_from(propriete(c, element.as_str(), ELEMENT, "Attributes")?).map_err(erreur)?;
        let (_, parametres, valeur, type_contenu) = secret(c, session, element)?;
        let mut proprietes: HashMap<String, Value> = HashMap::new();
        proprietes.insert(format!("{ELEMENT}.Label"), Value::from(etiquette));
        proprietes.insert(format!("{ELEMENT}.Attributes"), Value::from(attributs));
        let (nouveau, invite): (OwnedObjectPath, OwnedObjectPath) = appeler(c, LOGIN, COLLECTION, "CreateItem",
            &(proprietes, (session, parametres, valeur.clone(), type_contenu), true))?;
        if invite.as_str() != RIEN || nouveau.as_str() == RIEN {
            return Ok(None);
        }
        if secret(c, session, &nouveau)?.2 != valeur {
            return Ok(None);
        }
    }
    Ok(Some(elements.len()))
}

/// « …/collection/Default_5fKeyring » → « Default_Keyring.keyring » : le
/// chemin D-Bus échappe ce qui n'est pas une lettre ou un chiffre.
pub fn fichier_de(chemin: &str) -> String {
    let nom = chemin.rsplit('/').next().unwrap_or("");
    let mut sortie = String::new();
    let mut i = 0;
    let o = nom.as_bytes();
    while i < o.len() {
        if o[i] == b'_' && i + 2 < o.len() {
            if let Ok(v) = u8::from_str_radix(&nom[i + 1..i + 3], 16) {
                if nom[i + 1..i + 3].chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)) {
                    sortie.push(v as char);
                    i += 3;
                    continue;
                }
            }
        }
        sortie.push(o[i] as char);
        i += 1;
    }
    format!("{sortie}.keyring")
}

/// Le travail entier. Rend toujours (le programme sort en 0).
pub fn passer(attente: std::time::Duration) {
    let c = match Connection::session() {
        Ok(c) => c,
        Err(e) => return dire(&format!("service des secrets injoignable ({e})")),
    };
    let defaut: OwnedObjectPath = match appeler::<_, OwnedObjectPath>(&c, RACINE, SERVICE, "ReadAlias", &("default",)) {
        Ok(d) => d,
        Err(e) => return dire(&format!("service des secrets injoignable ({e})")),
    };
    let defaut = defaut.as_str().to_string();
    if defaut == RIEN || defaut == LOGIN {
        return;
    }
    let existe = propriete(&c, RACINE, SERVICE, "Collections").and_then(chemins).is_ok_and(|l| l.iter().any(|p| p.as_str() == LOGIN));
    if !existe || ferme(&c, LOGIN).unwrap_or(true) {
        return dire("pas de trousseau login ouvert a la connexion : rien a faire");
    }
    let fin = std::time::Instant::now() + attente;
    while ferme(&c, &defaut).unwrap_or(true) {
        if std::time::Instant::now() > fin {
            return dire("l ancien trousseau est reste ferme : on reessaiera au prochain demarrage");
        }
        std::thread::sleep(std::time::Duration::from_secs(if attente.as_secs() < 60 { 1 } else { 10 }));
    }
    let session: OwnedObjectPath = match appeler::<_, (OwnedValue, OwnedObjectPath)>(&c, RACINE, SERVICE, "OpenSession", &("plain", Value::from(""))) {
        Ok((_, s)) => s,
        Err(e) => return dire(&format!("copie interrompue ({e}) : rien n est change")),
    };
    let copies = match copier(&c, &session, &defaut) {
        Ok(Some(n)) => n,
        Ok(None) => return dire("une copie ne relit pas le meme secret : rien n est change"),
        Err(e) => return dire(&format!("copie interrompue ({e}) : rien n est change")),
    };
    let donnees = std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from).unwrap_or_else(|| crate::commun::maison().join(".local/share"));
    let ancien = donnees.join("keyrings").join(fichier_de(&defaut));
    if ancien.exists() {
        let mut copie = ancien.as_os_str().to_owned();
        copie.push(".avant-login");
        let _ = std::fs::copy(&ancien, copie);
    }
    let login = OwnedObjectPath::try_from(LOGIN).expect("chemin valide");
    if let Err(e) = appeler::<_, ()>(&c, RACINE, SERVICE, "SetAlias", &("default", &login)) {
        return dire(&format!("le trousseau par defaut n a pas pu changer ({e})"));
    }
    // Les éléments un par un, puis le trousseau : vide, il ne demandera plus
    // jamais à être ouvert.
    if let Ok(elements) = propriete(&c, &defaut, COLLECTION, "Items").and_then(chemins) {
        for e in elements {
            let _ = appeler::<_, OwnedObjectPath>(&c, e.as_str(), ELEMENT, "Delete", &());
        }
    }
    let invite = appeler::<_, OwnedObjectPath>(&c, &defaut, COLLECTION, "Delete", &()).map(|p| p.as_str().to_string()).unwrap_or_default();
    dire(&format!("{copies} secret(s) ranges dans login, qui s ouvre a la connexion{}",
                  if invite == RIEN { "" } else { " ; l ancien trousseau, vide, reste a supprimer" }));
}

#[cfg(test)]
mod essais {
    #[test]
    fn le_fichier_d_un_trousseau() {
        assert_eq!(super::fichier_de("/org/freedesktop/secrets/collection/Default_5fKeyring"), "Default_Keyring.keyring");
        assert_eq!(super::fichier_de("/org/freedesktop/secrets/collection/login"), "login.keyring");
    }
}
