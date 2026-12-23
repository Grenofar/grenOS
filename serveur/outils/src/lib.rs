//! grenOS Serveur : tout ce que partagent le serveur et le PC qui le gère.
//!
//! LE PRINCIPE : RIEN NE TOURNE POUR RIEN. Un serveur grenOS n'a aucun
//! programme de gestion en fond. Le PC qui gère ouvre une connexion SSH ;
//! systemd lance alors le serveur SSH (il ne tournait pas), qui lance
//! `grenserveur api`. L'application se ferme : tout s'arrête, zéro mémoire.
//!
//! - `appairage` : le code affiché par le serveur, tapé sur le PC qui gère.
//! - `api`       : le protocole (une ligne JSON par message, dans SSH).
//! - `gestion`   : le côté du PC qui gère : la liste, les connexions.
//! - `activite`  : ce que ce PC a demandé à ses serveurs, compté.
//! - `etat`, `services`, `stockage`, `applis` : ce que le serveur sait faire.
//! - `gren`, `grenget` : les commandes tapées sur le serveur.
//! - `hote`      : faire d'un grenOS ordinaire, ou d'un Windows, un serveur.

pub mod activite;
pub mod api;
pub mod appairage;
pub mod applis;
pub mod commun;
pub mod etat;
pub mod garage;
pub mod gestion;
pub mod hote;
pub mod mcp;
pub mod passage;
pub mod reunion;
pub mod s3;
pub mod services;
pub mod stockage;

#[cfg(unix)]
pub mod gren;
#[cfg(unix)]
pub mod grenget;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
