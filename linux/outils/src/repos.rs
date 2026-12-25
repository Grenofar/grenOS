//! Éteindre l'écran quand personne ne touche à rien (25 décembre).
//!
//! Avant, l'écran de grenOS ne s'éteignait jamais, même sur un portable sur
//! batterie. Et les applications qui demandent « n'éteins pas l'écran » (une
//! vidéo, un appel, GameMode) parlaient dans le vide : personne ne répondait
//! au nom `org.freedesktop.ScreenSaver`, et chacune laissait une erreur au
//! journal.
//!
//! `grenos-ecran-repos` tient ce nom et compte les demandes. Il éteint les
//! écrans après le délai choisi dans Paramètres › Écran, sauf si :
//! - une application l'a demandé (vidéo, appel, jeu par GameMode) ;
//! - une fenêtre en plein écran se voit. Pour X, une manette ne « touche » à
//!   rien : sans cette règle, l'écran s'éteindrait en pleine partie. Un jeu
//!   laissé en plein écran DERRIÈRE une autre fenêtre ne compte pas.
//!
//! LE DÉLAI REPART quand ce qui l'empêchait s'arrête : à la fin d'un film de
//! deux heures, l'écran ne s'éteint pas au nez.
//!
//! Par défaut : jamais, comme avant. C'est la personne qui choisit.

use std::collections::BTreeMap;
use std::time::Duration;

/// Les délais proposés, en minutes. 0 : jamais.
pub const CHOIX: [u32; 5] = [0, 5, 10, 15, 30];

/// Le fichier du réglage, dans ~/.config/grenos.
pub const REGLAGE: &str = "ecran-repos";

/// Ce qui est écrit dans le réglage, en minutes. Un fichier absent, vide ou
/// illisible veut dire « jamais » : dans le doute, l'écran reste allumé.
pub fn minutes_de(texte: &str) -> u32 {
    texte.trim().parse().ok().filter(|m| CHOIX.contains(m)).unwrap_or(0)
}

pub fn minutes() -> u32 {
    let maison = std::env::var("HOME").unwrap_or_default();
    minutes_de(&std::fs::read_to_string(format!("{maison}/.config/grenos/{REGLAGE}")).unwrap_or_default())
}

/// Faut-il éteindre ? `sans_rien` : depuis le dernier clavier ou souris ;
/// `depuis_empeche` : depuis la dernière fois que quelque chose l'interdisait.
pub fn a_eteindre(delai: Duration, sans_rien: Duration, depuis_empeche: Option<Duration>) -> bool {
    !delai.is_zero() && sans_rien.min(depuis_empeche.unwrap_or(Duration::MAX)) >= delai
}

/// Les demandes « n'éteins pas l'écran » : un numéro pour chacune, et le client
/// du bus qui la tient.
#[derive(Default)]
pub struct Demandes {
    dernier: u32,
    tenues: BTreeMap<u32, (String, String)>,
}

impl Demandes {
    /// Rend le numéro à redonner pour lever la demande ; jamais 0.
    pub fn ajouter(&mut self, client: &str, application: &str) -> u32 {
        loop {
            self.dernier = self.dernier.wrapping_add(1);
            if self.dernier != 0 && !self.tenues.contains_key(&self.dernier) {
                break;
            }
        }
        self.tenues.insert(self.dernier, (client.into(), application.into()));
        self.dernier
    }

    /// Seul celui qui a demandé peut lever sa demande.
    pub fn retirer(&mut self, client: &str, numero: u32) {
        if self.tenues.get(&numero).is_some_and(|d| d.0 == client) {
            self.tenues.remove(&numero);
        }
    }

    /// Un client est parti, ou a planté : ses demandes partent avec lui, sinon
    /// l'écran ne s'éteindrait plus jamais.
    pub fn oublier(&mut self, client: &str) {
        self.tenues.retain(|_, d| d.0 != client);
    }

    pub fn aucune(&self) -> bool {
        self.tenues.is_empty()
    }
}

/// Une fenêtre montrée : sa place, et si elle est en plein écran.
#[derive(Clone, Copy)]
pub struct Fenetre {
    pub x: i32,
    pub y: i32,
    pub largeur: i32,
    pub hauteur: i32,
    pub pleine: bool,
}

/// Voit-on une fenêtre en plein écran ? De la plus haute à la plus basse : elle
/// compte si rien, au-dessus, ne couvre son milieu.
pub fn plein_ecran_visible(fenetres: &[Fenetre]) -> bool {
    fenetres.iter().enumerate().any(|(i, f)| {
        let (mx, my) = (f.x + f.largeur / 2, f.y + f.hauteur / 2);
        f.pleine && !fenetres[..i].iter().any(|h| (h.x..h.x + h.largeur).contains(&mx) && (h.y..h.y + h.hauteur).contains(&my))
    })
}

/// La partie X11 : l'inactivité, les fenêtres en plein écran, et l'écran.
pub mod x {
    use std::time::Duration;
    use x11rb::connection::Connection;
    use x11rb::protocol::dpms::{self, DPMSMode};
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, ScreenSaver, Window};
    use x11rb::protocol::screensaver;
    use x11rb::rust_connection::RustConnection;

    type R<T> = Result<T, Box<dyn std::error::Error>>;

    pub struct Ecran {
        c: RustConnection,
        racine: Window,
        fenetres: u32,
        etat: u32,
        plein: u32,
        cachee: u32,
        genre: u32,
        fond: [u32; 2],
    }

    impl Ecran {
        pub fn ouvrir() -> R<Self> {
            let (c, n) = x11rb::connect(None)?;
            let racine = c.setup().roots[n].root;
            let atome = |n: &str| -> R<u32> { Ok(c.intern_atom(false, n.as_bytes())?.reply()?.atom) };
            let (fenetres, etat) = (atome("_NET_CLIENT_LIST_STACKING")?, atome("_NET_WM_STATE")?);
            let (plein, cachee) = (atome("_NET_WM_STATE_FULLSCREEN")?, atome("_NET_WM_STATE_HIDDEN")?);
            let genre = atome("_NET_WM_WINDOW_TYPE")?;
            let fond = [atome("_NET_WM_WINDOW_TYPE_DESKTOP")?, atome("_NET_WM_WINDOW_TYPE_DOCK")?];
            if !dpms::capable(&c)?.reply()?.capable {
                return Err("cet écran ne sait pas s'éteindre".into());
            }
            Ok(Ecran { c, racine, fenetres, etat, plein, cachee, genre, fond })
        }

        /// Depuis combien de temps ni clavier, ni souris.
        pub fn sans_rien(&self) -> R<Duration> {
            Ok(Duration::from_millis(screensaver::query_info(&self.c, self.racine)?.reply()?.ms_since_user_input.into()))
        }

        fn liste(&self, fenetre: Window, atome: u32, genre: AtomEnum, combien: u32) -> R<Vec<u32>> {
            Ok(self.c.get_property(false, fenetre, atome, genre, 0, combien)?.reply()?.value32().map(|v| v.collect()).unwrap_or_default())
        }

        /// Cette fenêtre, si on la montre : ni réduite, ni le bureau, ni la barre.
        fn montree(&self, f: Window) -> R<Option<super::Fenetre>> {
            let etat = self.liste(f, self.etat, AtomEnum::ATOM, 64)?;
            if etat.contains(&self.cachee) || self.liste(f, self.genre, AtomEnum::ATOM, 16)?.iter().any(|g| self.fond.contains(g)) {
                return Ok(None);
            }
            let g = self.c.get_geometry(f)?.reply()?;
            let ou = self.c.translate_coordinates(f, self.racine, 0, 0)?.reply()?;
            Ok(Some(super::Fenetre {
                x: ou.dst_x.into(),
                y: ou.dst_y.into(),
                largeur: g.width.into(),
                hauteur: g.height.into(),
                pleine: etat.contains(&self.plein),
            }))
        }

        /// Une fenêtre en plein écran, sur n'importe quel écran, et qu'on voit.
        pub fn plein_ecran(&self) -> R<bool> {
            // Le gestionnaire de fenêtres les donne de la plus basse à la plus
            // haute. Une fenêtre fermée entre-temps n'est pas une panne.
            let ids = self.liste(self.racine, self.fenetres, AtomEnum::WINDOW, 4096)?;
            let vues: Vec<_> = ids.iter().rev().filter_map(|f| self.montree(*f).ok().flatten()).collect();
            Ok(super::plein_ecran_visible(&vues))
        }

        pub fn allume(&self) -> R<bool> {
            let i = dpms::info(&self.c)?.reply()?;
            Ok(!i.state || i.power_level == DPMSMode::ON)
        }

        /// Les délais du serveur restent à zéro : c'est nous qui décidons. Il
        /// rallume tout seul à la première touche ou au premier mouvement.
        pub fn eteindre(&self) -> R<()> {
            dpms::set_timeouts(&self.c, 0, 0, 0)?.check()?;
            dpms::enable(&self.c)?.check()?;
            dpms::force_level(&self.c, DPMSMode::OFF)?.check()?;
            Ok(())
        }

        /// Rallumé : on rend le serveur comme la session l'avait réglé.
        pub fn rendre(&self) -> R<()> {
            Ok(dpms::disable(&self.c)?.check()?)
        }

        /// Comme si on venait de toucher le clavier.
        pub fn activite(&self) -> R<()> {
            if !self.allume()? {
                dpms::force_level(&self.c, DPMSMode::ON)?.check()?;
            }
            Ok(self.c.force_screen_saver(ScreenSaver::RESET)?.check()?)
        }
    }
}

#[cfg(test)]
mod essais {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    #[test]
    fn le_reglage_dans_le_doute_laisse_l_ecran_allume() {
        assert_eq!(minutes_de("10\n"), 10);
        for t in ["", "0", "jamais", "-5", "1", "7", "99999999999"] {
            assert_eq!(minutes_de(t), 0, "{t:?}");
        }
    }

    #[test]
    fn on_eteint_apres_le_delai_et_jamais_au_nez() {
        assert!(!a_eteindre(Duration::ZERO, 600 * MIN, None), "« jamais » veut dire jamais");
        assert!(!a_eteindre(5 * MIN, 4 * MIN, None));
        assert!(a_eteindre(5 * MIN, 5 * MIN, None));
        // Un film de deux heures vient de finir : le délai repart de là.
        assert!(!a_eteindre(5 * MIN, 120 * MIN, Some(MIN)));
        assert!(a_eteindre(5 * MIN, 125 * MIN, Some(5 * MIN)));
    }

    #[test]
    fn un_jeu_oublie_derriere_ne_compte_pas() {
        let f = |x, largeur, pleine| Fenetre { x, y: 0, largeur, hauteur: 1080, pleine };
        let (jeu, discord, a_cote) = (f(0, 1920, true), f(0, 1920, false), f(1920, 1920, false));
        assert!(plein_ecran_visible(&[jeu]));
        assert!(plein_ecran_visible(&[a_cote, jeu]), "sur l'autre écran : le jeu se voit toujours");
        assert!(!plein_ecran_visible(&[discord, jeu]), "derrière Discord : on ne joue plus");
        assert!(plein_ecran_visible(&[f(1500, 400, false), jeu]), "un petit chat posé dessus");
        assert!(!plein_ecran_visible(&[discord, a_cote]) && !plein_ecran_visible(&[]));
    }

    #[test]
    fn les_demandes_vivent_et_meurent_avec_leur_client() {
        let mut d = Demandes::default();
        let (a, b) = (d.ajouter(":1.5", "Firefox"), d.ajouter(":1.9", "mpv"));
        assert!(a != 0 && b != a && !d.aucune());
        d.retirer(":1.9", a);
        d.oublier(":1.9");
        assert!(!d.aucune(), "un autre client ne lève pas la demande de Firefox");
        d.retirer(":1.5", a);
        assert!(d.aucune());
        d.retirer(":1.5", a);
        // Le compteur fait le tour sans jamais rendre 0 ni un numéro déjà pris.
        d.dernier = u32::MAX - 1;
        let c = d.ajouter(":1.5", "x");
        d.dernier = u32::MAX - 1;
        assert_eq!((c, d.ajouter(":1.5", "y")), (u32::MAX, 1));
    }
}
