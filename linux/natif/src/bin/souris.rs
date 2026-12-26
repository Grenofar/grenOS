//! grenos-souris : la vitesse de la souris, le sens de la molette et le pavé
//! tactile (26 décembre, Réglages › Clavier et souris).
//!
//! Xorg donne ces réglages à chaque appareil (pilote libinput), et les oublie
//! quand on le débranche. Un `xinput set-prop` au démarrage aurait donc
//! marché jusqu'à la première souris rebranchée. Ce programme les pose, puis
//! dort jusqu'à ce qu'un appareil arrive, et les repose.
//!
//! IL NE TOURNE QUE SI QUELQU'UN A RÉGLÉ QUELQUE CHOSE : sans le fichier
//! ~/.config/grenos/souris, la session ne le lance pas, et rien ne change.
//!
//!   grenos-souris          poser les réglages et rester (un seul à la fois)
//!   grenos-souris --etat   ce que les appareils ont en ce moment, en JSON

use std::collections::BTreeMap;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener};

use natif::dire;
use x11rb::connection::Connection;
use x11rb::protocol::xinput::{self, ConnectionExt as _, DeviceType, XIEventMask};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

const VITESSE: &str = "libinput Accel Speed";
const NATUREL: &str = "libinput Natural Scrolling Enabled";
const TOUCHER: &str = "libinput Tapping Enabled";

/// Les réglages gardés. Ce qui est absent n'est pas touché.
#[derive(Default, Debug, PartialEq, Clone)]
struct Reglages {
    vitesse: Option<f32>,
    naturel: Option<bool>,
    pave_naturel: Option<bool>,
    pave_toucher: Option<bool>,
}

fn lire(texte: &str) -> Reglages {
    let v: BTreeMap<&str, &str> = texte.lines().filter_map(|l| l.trim().split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect();
    let oui = |cle: &str| match v.get(cle) {
        Some(&"oui") => Some(true),
        Some(&"non") => Some(false),
        _ => None,
    };
    Reglages {
        // libinput refuse ce qui sort de -1..1, et « nan » passerait `clamp`.
        vitesse: v.get("vitesse").and_then(|t| t.parse::<f32>().ok()).filter(|n| n.is_finite()).map(|n| n.clamp(-1.0, 1.0)),
        naturel: oui("naturel"),
        pave_naturel: oui("pave_naturel"),
        pave_toucher: oui("pave_toucher"),
    }
}

fn fichier() -> std::path::PathBuf {
    std::path::Path::new(&std::env::var("HOME").unwrap_or_default()).join(".config/grenos/souris")
}

struct X {
    c: RustConnection,
    racine: u32,
}

/// Un pointeur que libinput mène, et ses réglages du moment.
struct Appareil {
    id: u16,
    vitesse: Option<f32>,
    naturel: Option<bool>,
    /// Seuls les pavés tactiles l'ont.
    toucher: Option<bool>,
}

impl X {
    fn ouvrir() -> Option<X> {
        let (c, ecran) = x11rb::connect(None).ok()?;
        let racine = c.setup().roots.get(ecran)?.root;
        c.xinput_xi_query_version(2, 2).ok()?.reply().ok()?;
        Some(X { c, racine })
    }

    /// Sans la créer : un nom que le pilote n'a pas posé n'existe pas (0).
    fn atome(&self, nom: &str, existe: bool) -> Option<u32> {
        self.c.intern_atom(existe, nom.as_bytes()).ok()?.reply().ok().map(|r| r.atom).filter(|a| *a != 0)
    }

    fn octets(&self, id: u16, nom: &str) -> Option<Vec<u8>> {
        let r = self.c.xinput_xi_get_property(id, false, self.atome(nom, true)?, u32::from(AtomEnum::ANY), 0, 4).ok()?.reply().ok()?;
        match r.items {
            xinput::XIGetPropertyItems::Data8(d) => Some(d),
            xinput::XIGetPropertyItems::Data32(d) => Some(d.iter().flat_map(|n| n.to_ne_bytes()).collect()),
            _ => None,
        }
        .filter(|d| !d.is_empty())
    }

    fn appareils(&self) -> Vec<Appareil> {
        let Some(r) = self.c.xinput_xi_query_device(0u16).ok().and_then(|c| c.reply().ok()) else { return Vec::new() };
        r.infos
            .iter()
            .filter(|i| i.type_ == DeviceType::SLAVE_POINTER)
            .map(|i| {
                let un = |nom| self.octets(i.deviceid, nom).map(|o| o[0] != 0);
                Appareil {
                    id: i.deviceid,
                    vitesse: self.octets(i.deviceid, VITESSE).and_then(|o| Some(f32::from_ne_bytes(o.get(..4)?.try_into().ok()?))),
                    naturel: un(NATUREL),
                    toucher: un(TOUCHER),
                }
            })
            .filter(|a| a.vitesse.is_some() || a.naturel.is_some())
            .collect()
    }

    fn poser_oui_non(&self, id: u16, nom: &str, oui: bool) {
        if let Some(a) = self.atome(nom, true) {
            let d = xinput::XIChangePropertyAux::Data8(vec![u8::from(oui)]);
            let _ = self.c.xinput_xi_change_property(id, PropMode::REPLACE, a, u32::from(AtomEnum::INTEGER), 1, &d);
        }
    }

    fn poser_vitesse(&self, id: u16, v: f32) {
        if let (Some(a), Some(flottant)) = (self.atome(VITESSE, true), self.atome("FLOAT", false)) {
            let d = xinput::XIChangePropertyAux::Data32(vec![u32::from_ne_bytes(v.to_ne_bytes())]);
            let _ = self.c.xinput_xi_change_property(id, PropMode::REPLACE, a, flottant, 1, &d);
        }
    }

    /// Pose ce qui diffère, et rend combien d'appareils ont changé.
    fn appliquer(&self, r: &Reglages) -> usize {
        let mut changes = 0;
        for a in self.appareils() {
            let pave = a.toucher.is_some();
            let naturel = if pave { r.pave_naturel } else { r.naturel };
            let mut touche = false;
            if let (Some(voulue), Some(la)) = (r.vitesse, a.vitesse) {
                if (voulue - la).abs() > 0.001 {
                    self.poser_vitesse(a.id, voulue);
                    touche = true;
                }
            }
            for (nom, voulu, la) in [(NATUREL, naturel, a.naturel), (TOUCHER, r.pave_toucher, a.toucher)] {
                if let (Some(v), Some(l)) = (voulu, la) {
                    if v != l {
                        self.poser_oui_non(a.id, nom, v);
                        touche = true;
                    }
                }
            }
            changes += usize::from(touche);
        }
        let _ = self.c.flush();
        // Un aller-retour : tout est posé quand on rend la main.
        let _ = self.c.get_input_focus().map(|c| c.reply());
        changes
    }
}

fn etat(x: &X) -> serde_json::Value {
    let tous = x.appareils();
    let souris: Vec<&Appareil> = tous.iter().filter(|a| a.toucher.is_none()).collect();
    let paves: Vec<&Appareil> = tous.iter().filter(|a| a.toucher.is_some()).collect();
    serde_json::json!({
        "souris": souris.len(),
        "paves": paves.len(),
        "vitesse": tous.iter().find_map(|a| a.vitesse).unwrap_or(0.0),
        "naturel": souris.iter().find_map(|a| a.naturel).unwrap_or(false),
        "pave_naturel": paves.iter().find_map(|a| a.naturel).unwrap_or(false),
        "pave_toucher": paves.iter().find_map(|a| a.toucher).unwrap_or(false),
    })
}

fn main() {
    let Some(x) = X::ouvrir() else {
        eprintln!("grenos-souris : pas de serveur X avec XInput 2");
        std::process::exit(1);
    };
    if std::env::args().any(|a| a == "--etat") {
        println!("{}", etat(&x));
        return;
    }
    let relire = || lire(&std::fs::read_to_string(fichier()).unwrap_or_default());
    let n = x.appliquer(&relire());
    dire(&format!("souris : reglages poses sur {n} appareil(s)"));

    // Un seul reste : une prise Unix abstraite, qui disparaît avec lui. Elle
    // porte le nom de l'écran : deux sessions ne se gênent pas.
    // SAFETY: getuid ne peut pas échouer.
    let nom = format!("grenos-souris-{}-{}", unsafe { libc::getuid() }, std::env::var("DISPLAY").unwrap_or_default());
    let Ok(_prise) = SocketAddr::from_abstract_name(nom).and_then(|a| UnixListener::bind_addr(&a)) else { return };

    // Un appareil arrive : l'événement « hiérarchie » de XInput 2.
    let masque = xinput::EventMask { deviceid: 0, mask: vec![XIEventMask::HIERARCHY] };
    if x.c.xinput_xi_select_events(x.racine, &[masque]).is_err() || x.c.flush().is_err() {
        return;
    }
    while let Ok(ev) = x.c.wait_for_event() {
        if matches!(ev, Event::XinputHierarchy(_)) {
            // Le pilote pose ses propriétés juste après l'annonce.
            std::thread::sleep(std::time::Duration::from_millis(300));
            while let Ok(Some(_)) = x.c.poll_for_event() {}
            x.appliquer(&relire());
        }
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn les_reglages() {
        assert_eq!(lire(""), Reglages::default());
        let r = lire("vitesse=0.4\nnaturel=oui\npave_toucher=non\nautre=1\n");
        assert_eq!(r, Reglages { vitesse: Some(0.4), naturel: Some(true), pave_naturel: None, pave_toucher: Some(false) });
        assert_eq!(lire("vitesse=9").vitesse, Some(1.0));
        assert_eq!(lire("vitesse=-9").vitesse, Some(-1.0));
        assert_eq!(lire("vitesse=nan").vitesse, None);
        assert_eq!(lire("vitesse=vite\nnaturel=peut-être"), Reglages::default());
    }
}
