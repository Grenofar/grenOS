//! /usr/lib/grenos/grenos-trousseau — voir src/trousseau.rs.
fn main() {
    let attente = std::env::var("GRENOS_TROUSSEAU_ATTENTE").ok().and_then(|v| v.parse().ok()).unwrap_or(3600);
    outils::trousseau::passer(std::time::Duration::from_secs(attente));
}
