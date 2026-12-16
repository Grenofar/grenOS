//! LES TOUCHES MULTIMÉDIA (16 décembre). Grenofar : « fais qu'on puisse
//! augmenter, diminuer le son, faire pause dans une vidéo direct depuis le
//! casque, en dongle et en Bluetooth ».
//!
//! Le casque (OW810) les envoie comme un clavier : par son dongle 2,4 GHz,
//! une interface HID qui dit KEY_VOLUMEUP, KEY_PLAYPAUSE… ; en Bluetooth,
//! bluez les reçoit par AVRCP et les rejoue sur un clavier virtuel (uinput).
//! Dans les deux cas, X les voit comme XF86AudioRaiseVolume, XF86AudioPlay…
//! — et openbox n'en faisait rien. Les claviers multimédia non plus.
//!
//! rc.xml lie maintenant ces touches à /usr/lib/grenos/grenos-media :
//! - le volume passe par wpctl, sur la sortie par défaut (le casque, quand il
//!   est branché), sans dépasser 100 % ;
//! - lecture et pause passent par MPRIS (D-Bus), ce que Firefox, Chromium,
//!   VLC, Spotify… exposent : la vidéo s'arrête même si sa fenêtre n'a pas
//!   le focus — même derrière un jeu.
//!
//! Le choix du lecteur est ici, sans D-Bus, pour que `cargo test` l'essaie.

/// Ce qu'on demande au lecteur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// XF86AudioPlay : la touche unique des casques et des claviers.
    Basculer,
    /// XF86AudioPause : seulement arrêter ce qui joue.
    Pause,
    Suivant,
    Precedent,
    Stop,
}

impl Action {
    pub fn depuis(mot: &str) -> Option<Action> {
        Some(match mot {
            "lecture" | "play-pause" => Action::Basculer,
            "pause" => Action::Pause,
            "suivant" | "next" => Action::Suivant,
            "precedent" | "previous" => Action::Precedent,
            "stop" => Action::Stop,
            _ => return None,
        })
    }
}

/// `PlaybackStatus` de MPRIS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Etat {
    Lecture,
    Pause,
    Arret,
}

impl Etat {
    pub fn depuis(statut: &str) -> Etat {
        match statut {
            "Playing" => Etat::Lecture,
            "Paused" => Etat::Pause,
            _ => Etat::Arret,
        }
    }
}

pub const PREFIXE: &str = "org.mpris.MediaPlayer2.";

/// Les noms D-Bus qui sont des lecteurs. Sans `playerctld` : il relaie un
/// autre lecteur, et le viser ferait agir deux fois sur la même vidéo.
pub fn lecteurs<'a>(noms: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    noms.into_iter()
        .filter(|n| n.starts_with(PREFIXE) && *n != "org.mpris.MediaPlayer2.playerctld")
        .map(str::to_string)
        .collect()
}

/// Qui reçoit quoi : (nom D-Bus, méthode MPRIS).
///
/// - Basculer : si quelque chose joue, on met en pause TOUT ce qui joue (une
///   vidéo et une musique en même temps : le casque veut le silence). Sinon,
///   on reprend celui qu'on a mis en pause en dernier (`dernier`), ou à
///   défaut le premier en pause, ou le premier tout court.
/// - Pause : ce qui joue, rien d'autre.
/// - Suivant, précédent, stop : celui qui joue, sinon celui en pause.
pub fn choisir(lecteurs: &[(String, Etat)], action: Action, dernier: Option<&str>) -> Vec<(String, &'static str)> {
    let jouent: Vec<&String> = lecteurs.iter().filter(|(_, e)| *e == Etat::Lecture).map(|(n, _)| n).collect();
    let en_pause = || lecteurs.iter().find(|(_, e)| *e == Etat::Pause).map(|(n, _)| n);
    let tous = |methode: &'static str| jouent.iter().map(|n| ((*n).clone(), methode)).collect::<Vec<_>>();
    match action {
        Action::Pause => tous("Pause"),
        Action::Basculer if !jouent.is_empty() => tous("Pause"),
        Action::Basculer => {
            let repris = dernier
                .and_then(|d| lecteurs.iter().find(|(n, e)| n == d && *e == Etat::Pause).map(|(n, _)| n))
                .or_else(en_pause)
                .or_else(|| lecteurs.first().map(|(n, _)| n));
            repris.map(|n| vec![(n.clone(), "Play")]).unwrap_or_default()
        }
        Action::Suivant | Action::Precedent | Action::Stop => {
            let methode = match action {
                Action::Suivant => "Next",
                Action::Precedent => "Previous",
                _ => "Stop",
            };
            jouent.first().copied().or_else(en_pause).map(|n| vec![(n.clone(), methode)]).unwrap_or_default()
        }
    }
}

/// Les arguments de wpctl pour une touche de volume : un pas de 5 %, jamais
/// au-delà de 100 % (`-l 1.0`), et monter ou baisser rend le son s'il était
/// coupé (comme sous Windows).
pub fn volume(mot: &str) -> Option<Vec<&'static str>> {
    Some(match mot {
        "plus" | "+" => vec!["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "5%+"],
        "moins" | "-" => vec!["set-volume", "@DEFAULT_AUDIO_SINK@", "5%-"],
        "muet" => vec!["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"],
        "micro-muet" => vec!["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(n: &str, e: Etat) -> (String, Etat) {
        (format!("{PREFIXE}{n}"), e)
    }

    #[test]
    fn seuls_les_lecteurs_et_pas_playerctld() {
        let noms = ["org.freedesktop.DBus", "org.mpris.MediaPlayer2.firefox.instance_1_42", "org.mpris.MediaPlayer2.playerctld", ":1.88"];
        assert_eq!(lecteurs(noms), vec!["org.mpris.MediaPlayer2.firefox.instance_1_42".to_string()]);
    }

    #[test]
    fn la_touche_met_en_pause_tout_ce_qui_joue() {
        let ls = [l("firefox", Etat::Lecture), l("vlc", Etat::Pause), l("spotify", Etat::Lecture)];
        let c = choisir(&ls, Action::Basculer, None);
        assert_eq!(c, vec![(ls[0].0.clone(), "Pause"), (ls[2].0.clone(), "Pause")]);
    }

    #[test]
    fn la_touche_reprend_celui_qu_on_a_arrete() {
        let ls = [l("vlc", Etat::Pause), l("firefox", Etat::Pause)];
        assert_eq!(choisir(&ls, Action::Basculer, Some(&ls[1].0)), vec![(ls[1].0.clone(), "Play")]);
        // Le dernier a disparu : le premier en pause.
        assert_eq!(choisir(&ls, Action::Basculer, Some("org.mpris.MediaPlayer2.parti")), vec![(ls[0].0.clone(), "Play")]);
        // Rien en pause : le premier, même arrêté.
        let arretes = [l("vlc", Etat::Arret)];
        assert_eq!(choisir(&arretes, Action::Basculer, None), vec![(arretes[0].0.clone(), "Play")]);
        assert!(choisir(&[], Action::Basculer, None).is_empty());
    }

    #[test]
    fn pause_ne_relance_jamais() {
        let ls = [l("vlc", Etat::Pause)];
        assert!(choisir(&ls, Action::Pause, None).is_empty());
    }

    #[test]
    fn suivant_vise_celui_qui_joue() {
        let ls = [l("vlc", Etat::Pause), l("spotify", Etat::Lecture)];
        assert_eq!(choisir(&ls, Action::Suivant, None), vec![(ls[1].0.clone(), "Next")]);
        assert_eq!(choisir(&ls[..1], Action::Precedent, None), vec![(ls[0].0.clone(), "Previous")]);
    }

    #[test]
    fn les_mots_et_le_volume() {
        assert_eq!(Action::depuis("lecture"), Some(Action::Basculer));
        assert_eq!(Action::depuis("--help"), None);
        assert_eq!(Etat::depuis("Playing"), Etat::Lecture);
        assert_eq!(Etat::depuis("Stopped"), Etat::Arret);
        assert_eq!(volume("plus").unwrap(), vec!["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", "5%+"]);
        assert!(volume("rm").is_none());
    }
}
