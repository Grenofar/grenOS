//! L'éditeur de ligne de GrenShell : le terminal en mode brut, la suite en
//! gris, la liste des propositions façon VS Code (3 décembre), la souris,
//! l'historique et les codes Alt.
//!
//! Grenofar : « comme VS Code, une petite interface avec les propositions,
//! on peut cliquer dedans ou naviguer avec flèche haut bas, Tab pour
//! accepter ». Elle s'ouvre toute seule pendant qu'on tape un mot qui a des
//! suites possibles ; ↑ ↓ (ou la molette) choisissent, Tab accepte, un clic
//! accepte, Échap ferme. Entrée lance la ligne telle qu'elle est écrite :
//! c'est un terminal, pas un éditeur.

use super::completion::{caractere_alt, prefixe_commun, Contexte};
use super::*;
use std::io::Write;

/// Le temps d'attendre un autre chiffre après Alt+1 (en millisecondes).
const ALT_PAUSE: i32 = 700;
/// Propositions visibles à la fois, comme VS Code.
const LISTE_LIGNES: usize = 8;
const SOURIS_OUI: &str = "\x1b[?1000h\x1b[?1006h";
const SOURIS_NON: &str = "\x1b[?1000l\x1b[?1006l";

fn touche_nommee(seq: &str) -> Option<&'static str> {
    Some(match seq {
        "\x1b[A" | "\x1bOA" | "\x10" => "haut",
        "\x1b[B" | "\x1bOB" | "\x0e" => "bas",
        "\x1b[C" | "\x1bOC" | "\x06" => "droite",
        "\x1b[D" | "\x1bOD" | "\x02" => "gauche",
        "\x1b[H" | "\x1bOH" | "\x1b[1~" | "\x1b[7~" | "\x01" => "debut",
        "\x1b[F" | "\x1bOF" | "\x1b[4~" | "\x1b[8~" | "\x05" => "fin",
        "\x1b[3~" => "suppr",
        "\x1b[1;5C" => "mot-droite",
        "\x1b[1;5D" => "mot-gauche",
        "\x1b[Z" => "tab-arriere",
        // Ctrl+Espace ouvre la liste, Échap la ferme, Page haut / bas la
        // parcourent par pages.
        "\x00" => "ouvrir-liste",
        "\x1b" => "echap",
        "\x1b[5~" => "page-haut",
        "\x1b[6~" => "page-bas",
        _ => return None,
    })
}

struct Liste {
    candidats: Vec<String>,
    choix: usize,
    haut: usize,
    premier_rang: usize,
    rang_question: usize,
    position_commande: bool,
    debut: usize,
    guillemet: String,
    /// Le rang de la ligne à l'écran, quand le terminal l'a dit.
    ecran: Option<i64>,
}

/// Le cycle de Tab : (début, candidats, indice, guillemet).
type Cycle = (usize, Vec<String>, usize, String);

pub struct Saisie {
    attente: Vec<char>,
    octets: Vec<u8>,
    rangs: usize,
    invite: String,
    texte: Vec<char>,
    pos: usize,
    ligne_aide: String,
    cycle: Option<Cycle>,
    liste: Option<Liste>,
    historique: Vec<String>,
    indice: usize,
    brouillon: Vec<char>,
    alt: String,
}

fn sortir(texte: &str) {
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(texte.as_bytes());
    let _ = o.flush();
}

fn pret(delai_ms: i32) -> bool {
    let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
    // SAFETY: poll lit et remplit `p`, à nous.
    unsafe { libc::poll(&mut p, 1, delai_ms) > 0 }
}

/// Le motif \x1b(?:\[<[0-9;]*[mM]|\[[0-9;]*[A-Za-z~]|O[A-Za-z]|.)? du Python.
fn sequence(a: &[char]) -> usize {
    if a.len() < 2 {
        return 1;
    }
    let chiffres = |d: usize| a[d..].iter().take_while(|c| c.is_ascii_digit() || **c == ';').count();
    if a[1] == '[' {
        if a.get(2) == Some(&'<') {
            let n = 3 + chiffres(3);
            if matches!(a.get(n), Some('m' | 'M')) {
                return n + 1;
            }
        }
        let n = 2 + chiffres(2);
        if a.get(n).is_some_and(|c| c.is_ascii_alphabetic() || *c == '~') {
            return n + 1;
        }
    }
    if a[1] == 'O' && a.get(2).is_some_and(|c| c.is_ascii_alphabetic()) {
        return 3;
    }
    2
}

impl Saisie {
    pub fn new() -> Self {
        Saisie {
            attente: Vec::new(), octets: Vec::new(), rangs: 0, invite: String::new(), texte: Vec::new(), pos: 0,
            ligne_aide: String::new(), cycle: None, liste: None, historique: Vec::new(), indice: 0, brouillon: Vec::new(), alt: String::new(),
        }
    }

    fn texte(&self) -> String {
        self.texte.iter().collect()
    }

    // -- le clavier
    fn lire_octets(&mut self) -> bool {
        let mut b = [0u8; 4096];
        // SAFETY: read remplit notre tampon.
        let n = unsafe { libc::read(0, b.as_mut_ptr().cast(), b.len()) };
        if n <= 0 {
            return false;
        }
        self.octets.extend_from_slice(&b[..n as usize]);
        // Un caractère coupé au milieu attend la suite ; une suite fausse
        // devient « � », comme le décodeur du Python.
        loop {
            match std::str::from_utf8(&self.octets) {
                Ok(s) => {
                    self.attente.extend(s.chars());
                    self.octets.clear();
                    break;
                }
                Err(e) => {
                    let bon = e.valid_up_to();
                    self.attente.extend(std::str::from_utf8(&self.octets[..bon]).unwrap_or("").chars());
                    match e.error_len() {
                        Some(l) => {
                            self.attente.push('\u{fffd}');
                            self.octets.drain(..bon + l);
                        }
                        None => {
                            self.octets.drain(..bon);
                            break;
                        }
                    }
                }
            }
        }
        true
    }

    /// Une touche : un caractère, ou une séquence d'échappement entière.
    /// None : le clavier est fermé.
    fn touche(&mut self) -> Option<String> {
        while self.attente.is_empty() {
            if !self.lire_octets() {
                return None;
            }
        }
        if self.attente[0] != '\x1b' {
            return Some(self.attente.remove(0).to_string());
        }
        if self.attente.len() == 1 && pret(50) {
            self.lire_octets();
        }
        let n = sequence(&self.attente).min(self.attente.len());
        Some(self.attente.drain(..n).collect())
    }

    // -- l'écran
    /// (texte, est_un_modèle) à montrer en gris après le curseur.
    fn suite_grise(&self) -> (String, bool) {
        if self.pos != self.texte.len() {
            return (String::new(), false);
        }
        let texte = self.texte();
        let ctx = Contexte::new(&texte);
        if !ctx.partiel.is_empty() && !ctx.candidats.is_empty() {
            let premier: Vec<char> = self.choisi(&ctx).trim_end_matches(' ').chars().collect();
            let n = ctx.partiel.chars().count();
            let tete: String = premier.iter().take(n).collect();
            if normal(&tete) == normal(&ctx.partiel) && premier.len() > n {
                return (premier[n..].iter().collect(), false);
            }
            return (String::new(), false);
        }
        if ctx.partiel.is_empty() && !ctx.modele.is_empty() && texte.ends_with(' ') {
            return (ctx.modele, true);
        }
        (String::new(), false)
    }

    fn colorer(&self, texte: &str) -> String {
        if !couleur() || texte.is_empty() {
            return texte.into();
        }
        let (mots, espace_fin) = jetons(texte);
        let Some(premier) = mots.first() else { return texte.into() };
        let c: Vec<char> = texte.chars().collect();
        let debut = premier.0;
        let fin = debut + c[debut..].iter().take_while(|x| !x.is_whitespace()).count();
        let brut: String = c[debut..fin].iter().collect();
        let complet = mots.len() > 1 || espace_fin;
        let teinte = if texte.trim_start().starts_with('!') {
            VIOLET
        } else if trouver(&premier.1).is_some() {
            BLEU
        } else if complet && which(&premier.1).is_none() {
            ROUGE
        } else {
            return texte.into();
        };
        format!("{}\x1b[1;38;2;{teinte}m{brut}\x1b[0m{}", c[..debut].iter().collect::<String>(), c[fin..].iter().collect::<String>())
    }

    fn dessiner(&mut self, final_: bool) {
        let colonnes = super::colonnes(80).max(10);
        let mut m = String::new();
        if self.rangs > 0 {
            m += &format!("\x1b[{}A", self.rangs);
        }
        m += "\r\x1b[J";
        m += &self.invite;
        let texte = self.texte();
        m += &self.colorer(&texte);
        let (suite, modele) = if final_ { (String::new(), false) } else { self.suite_grise() };
        if !suite.is_empty() {
            m += &pale(&suite, modele);
        }
        let total = largeur(&self.invite) + largeur(&texte) + largeur(&suite);
        let dernier = if total > 0 { (total - 1) / colonnes } else { 0 };
        let fin_rang;
        if self.liste.is_some() && !final_ {
            let lignes = self.lignes_liste(colonnes);
            if let Some(l) = self.liste.as_mut() {
                l.premier_rang = dernier + 1;
            }
            for l in &lignes {
                m += "\n";
                m += l;
            }
            fin_rang = dernier + lignes.len();
        } else if !self.ligne_aide.is_empty() && !final_ {
            m += "\n";
            m += &tronquer(&self.ligne_aide, colonnes - 1);
            fin_rang = dernier + 1;
        } else if total > 0 && total % colonnes == 0 {
            m += "\n";
            fin_rang = dernier + 1;
        } else {
            fin_rang = dernier;
        }
        if final_ {
            self.rangs = 0;
            sortir(&m);
            return;
        }
        let avant: String = self.texte[..self.pos].iter().collect();
        let curseur = largeur(&self.invite) + largeur(&avant);
        let (rang, col) = (curseur / colonnes, curseur % colonnes);
        if fin_rang > rang {
            m += &format!("\x1b[{}A", fin_rang - rang);
        }
        m += "\r";
        if col > 0 {
            m += &format!("\x1b[{col}C");
        }
        self.rangs = rang;
        if let Some(l) = self.liste.as_mut() {
            // Où est la ligne à l'écran ? Le terminal répond « ESC [ rang ;
            // col R » : c'est ce qui permet de savoir sur quelle proposition
            // tombe un clic.
            m += "\x1b[6n";
            l.rang_question = rang;
        }
        sortir(&m);
    }

    // -- la liste des propositions
    fn choisi(&self, ctx: &Contexte) -> String {
        match &self.liste {
            Some(l) if l.candidats == ctx.candidats => l.candidats[l.choix].clone(),
            _ => ctx.candidats[0].clone(),
        }
    }

    fn ouvrir_liste(&mut self, auto: bool, garder: bool) -> bool {
        let ctx = Contexte::new(&self.texte());
        let candidats: Vec<String> = ctx.candidats.iter().take(200).cloned().collect();
        if self.pos != self.texte.len() || candidats.is_empty() || ctx.bash {
            self.fermer_liste();
            return false;
        }
        if auto && (ctx.partiel.is_empty() || (candidats.len() == 1 && normal(candidats[0].trim_end_matches(' ')) == normal(&ctx.partiel))) {
            self.fermer_liste();
            return false;
        }
        let avant = self.liste.as_ref().filter(|_| garder).map(|l| l.candidats[l.choix].clone());
        let choix = avant.and_then(|a| candidats.iter().position(|x| *x == a)).unwrap_or(0);
        if self.liste.is_none() {
            sortir(SOURIS_OUI);
        }
        self.liste = Some(Liste { candidats, choix, haut: 0, premier_rang: 1, rang_question: 0, position_commande: ctx.position_commande, debut: ctx.debut, guillemet: ctx.guillemet, ecran: None });
        self.ligne_aide.clear();
        self.cadrer();
        true
    }

    fn fermer_liste(&mut self) {
        if self.liste.take().is_some() {
            sortir(SOURIS_NON);
        }
    }

    fn cadrer(&mut self) {
        let Some(l) = self.liste.as_mut() else { return };
        if l.choix < l.haut {
            l.haut = l.choix;
        } else if l.choix >= l.haut + LISTE_LIGNES {
            l.haut = l.choix + 1 - LISTE_LIGNES;
        }
    }

    fn bouger(&mut self, pas: i64) {
        let Some(l) = self.liste.as_mut() else { return };
        let n = l.candidats.len() as i64;
        l.choix = if pas.abs() == 1 { (l.choix as i64 + pas).rem_euclid(n) } else { (l.choix as i64 + pas).clamp(0, n - 1) } as usize;
        self.cadrer();
    }

    fn accepter_liste(&mut self) {
        let Some(l) = self.liste.as_ref() else { return };
        let insertion = inserer_candidat(&l.guillemet, &l.candidats[l.choix]);
        let debut = l.debut;
        self.remplacer(debut, &insertion);
        self.fermer_liste();
        // Un dossier accepté : son contenu se propose tout de suite.
        if self.texte.last() == Some(&'/') {
            self.ouvrir_liste(true, false);
        }
    }

    fn lignes_liste(&self, colonnes: usize) -> Vec<String> {
        let Some(l) = self.liste.as_ref() else { return Vec::new() };
        let visibles = &l.candidats[l.haut..(l.haut + LISTE_LIGNES).min(l.candidats.len())];
        let noms: Vec<String> = visibles.iter().map(|n| propre(&nom_visible(n))).collect();
        let genre = l.position_commande.then(|| t("command", "commande"));
        let place = (colonnes - 2).min(24.max(noms.iter().map(|n| largeur(n)).max().unwrap_or(0) + 14));
        let mut lignes = Vec::new();
        for (i, nom) in noms.iter().enumerate() {
            let vrai = visibles[i].trim_end_matches(' ');
            let sorte = genre.clone().unwrap_or_else(|| if vrai.ends_with('/') { t("folder", "dossier") } else { String::new() });
            let gauche = format!("{}{nom}", if l.haut + i == l.choix { " ▸ " } else { "   " });
            let remplir = (place as i64 - largeur(&gauche) as i64 - largeur(&sorte) as i64 - 1).max(1) as usize;
            let mut texte = tronquer(&format!("{gauche}{}{sorte} ", " ".repeat(remplir)), place);
            texte += &" ".repeat(place.saturating_sub(largeur(&texte)));
            if !couleur() {
                lignes.push(texte);
            } else if l.haut + i == l.choix {
                lignes.push(format!("\x1b[1;48;2;59;130;246;38;2;255;255;255m{texte}\x1b[0m"));
            } else {
                lignes.push(format!("\x1b[48;2;30;35;52;38;2;{BLANC}m{texte}\x1b[0m"));
            }
        }
        let n = l.candidats.len();
        let bas = t(&format!("{}/{n} · ↑↓ choose · Tab accept · Esc close", l.choix + 1), &format!("{}/{n} · ↑↓ choisir · Tab accepter · Échap fermer", l.choix + 1));
        lignes.push(gris(&tronquer(&format!(" {bas}"), colonnes - 1)));
        lignes
    }

    /// Une réponse de position, ou un clic / la molette dans la liste.
    fn souris_ou_position(&mut self, seq: &str) -> bool {
        let corps = &seq[2..];
        if let Some(r) = corps.strip_suffix('R') {
            if let Some((rang, col)) = r.split_once(';') {
                if rang.chars().all(|c| c.is_ascii_digit()) && col.chars().all(|c| c.is_ascii_digit()) && !rang.is_empty() && !col.is_empty() {
                    if let Some(l) = self.liste.as_mut() {
                        l.ecran = Some(rang.parse::<i64>().unwrap_or(0) - l.rang_question as i64);
                    }
                    return true;
                }
            }
        }
        let Some(souris) = corps.strip_prefix('<') else { return false };
        let presse = souris.ends_with('M');
        let Some(nombres) = souris.strip_suffix(['m', 'M']) else { return false };
        let n: Vec<i64> = nombres.split(';').filter_map(|x| x.parse().ok()).collect();
        if n.len() != 3 || nombres.split(';').count() != 3 {
            return false;
        }
        if self.liste.is_none() {
            return true;
        }
        let (bouton, y) = (n[0], n[2]);
        if bouton == 64 {
            self.bouger(-1);
        } else if bouton == 65 {
            self.bouger(1);
        } else if bouton == 0 && presse {
            if let Some(l) = self.liste.as_mut() {
                if let Some(ecran) = l.ecran {
                    let i = y - (ecran + l.premier_rang as i64);
                    if i >= 0 && (i as usize) < LISTE_LIGNES.min(l.candidats.len() - l.haut) {
                        l.choix = l.haut + i as usize;
                        self.accepter_liste();
                    }
                }
            }
        }
        self.dessiner(false);
        true
    }

    // -- les gestes
    fn remplacer(&mut self, debut: usize, insertion: &str) {
        self.texte.truncate(debut);
        self.texte.extend(insertion.chars());
        self.pos = self.texte.len();
    }

    fn montrer_liste(&mut self, candidats: &[String], actuel: usize) {
        let noms: Vec<String> = candidats.iter().enumerate().map(|(i, n)| {
            let v = nom_visible(n);
            if i == actuel { g(BLANC, &v) } else { gris(&v) }
        }).collect();
        self.ligne_aide = format!("{}{}", c(VIOLET, "↳ "), noms.join("  "));
    }

    fn tabulation(&mut self, sens: i64) {
        self.pos = self.texte.len();
        if let Some((debut, candidats, i, guillemet)) = self.cycle.take() {
            let i = (i as i64 + sens).rem_euclid(candidats.len() as i64) as usize;
            self.remplacer(debut, &inserer_candidat(&guillemet, &candidats[i]));
            self.montrer_liste(&candidats, i);
            self.cycle = Some((debut, candidats, i, guillemet));
            return;
        }
        let ctx = Contexte::new(&self.texte());
        if ctx.candidats.is_empty() {
            self.ligne_aide = ctx.formulation();
            return;
        }
        if ctx.candidats.len() == 1 {
            self.remplacer(ctx.debut, &inserer_candidat(&ctx.guillemet, &ctx.candidats[0]));
            self.ligne_aide.clear();
            return;
        }
        let commun = prefixe_commun(&ctx.candidats.iter().map(|n| n.trim_end_matches(' ').to_string()).collect::<Vec<_>>());
        if commun.chars().count() > ctx.partiel.chars().count() && commun.starts_with(&ctx.partiel) {
            self.remplacer(ctx.debut, &format!("{}{commun}", ctx.guillemet));
            self.ouvrir_liste(false, false);
            return;
        }
        // Plusieurs possibles : la liste, comme VS Code (3 décembre).
        self.ouvrir_liste(false, false);
        if sens < 0 {
            if let Some(l) = self.liste.as_mut() {
                l.choix = l.candidats.len() - 1;
            }
            self.cadrer();
        }
    }

    fn accepter_suite(&mut self) -> bool {
        let (suite, modele) = self.suite_grise();
        if !suite.is_empty() && !modele {
            let ctx = Contexte::new(&self.texte());
            let choisi = self.choisi(&ctx);
            self.remplacer(ctx.debut, &inserer_candidat(&ctx.guillemet, &choisi));
            self.fermer_liste();
            return true;
        }
        false
    }

    /// Une ligne tapée ; None quand le clavier se ferme (Ctrl+D sur une
    /// ligne vide).
    pub fn lire_ligne(&mut self, invite: &str, historique: &[String]) -> Option<String> {
        self.invite = invite.into();
        self.texte.clear();
        self.pos = 0;
        self.rangs = 0;
        self.ligne_aide.clear();
        self.cycle = None;
        self.liste = None;
        self.historique = historique.to_vec();
        self.indice = self.historique.len();
        self.brouillon.clear();
        self.alt.clear();
        // SAFETY: tcgetattr/tcsetattr sur l'entrée, avec nos structures.
        let ancien = unsafe {
            let mut a: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut a) != 0 {
                return None;
            }
            let mut brut = a;
            brut.c_iflag &= !(libc::ICRNL | libc::INLCR | libc::IXON);
            brut.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ISIG | libc::IEXTEN);
            brut.c_cc[libc::VMIN] = 1;
            brut.c_cc[libc::VTIME] = 0;
            libc::tcsetattr(0, libc::TCSADRAIN, &brut);
            a
        };
        let r = self.boucle();
        self.fermer_liste();
        // SAFETY: on remet le terminal comme il était.
        unsafe { libc::tcsetattr(0, libc::TCSADRAIN, &ancien) };
        r
    }

    fn boucle(&mut self) -> Option<String> {
        self.dessiner(false);
        loop {
            if !self.alt.is_empty() && self.attente.is_empty() && !pret(ALT_PAUSE) {
                self.poser_alt();
                self.dessiner(false);
                continue;
            }
            let Some(touche) = self.touche() else {
                // Le clavier est fermé : comme Ctrl+D.
                self.dessiner(true);
                sortir("\n");
                return None;
            };
            let car: Vec<char> = touche.chars().collect();
            if car.len() == 2 && car[0] == '\x1b' && car[1].is_ascii_digit() {
                self.alt = crate::alt_codes::ajouter(&self.alt, car[1]);
                let lettre = caractere_alt(&self.alt);
                let montre = match lettre {
                    Some(l) if imprimable(l) => g(BLANC, &l.to_string()),
                    _ => "…".into(),
                };
                self.ligne_aide = format!("{}{}{montre}", c(VIOLET, "↳ "), gris(&format!("Alt + {} → ", self.alt)));
                self.dessiner(false);
                continue;
            }
            if !self.alt.is_empty() {
                self.poser_alt();
            }
            match self.geste(&touche) {
                Geste::Continuer => {}
                Geste::Ligne(l) => return Some(l),
                Geste::Fin => return None,
            }
        }
    }

    fn poser_alt(&mut self) {
        let lettre = caractere_alt(&self.alt);
        self.alt.clear();
        self.ligne_aide.clear();
        if let Some(l) = lettre.filter(|l| *l != '\n') {
            self.texte.insert(self.pos, l);
            self.pos += 1;
        }
    }

    fn mot_avant(&self) -> usize {
        let mut p = self.pos;
        while p > 0 && self.texte[p - 1] == ' ' {
            p -= 1;
        }
        while p > 0 && self.texte[p - 1] != ' ' {
            p -= 1;
        }
        p
    }

    fn geste(&mut self, touche: &str) -> Geste {
        if touche.starts_with("\x1b[") && self.souris_ou_position(touche) {
            return Geste::Continuer;
        }
        let mut t_: &str = touche_nommee(touche).unwrap_or(touche);
        let mut garder_cycle = false;
        if self.liste.is_some() {
            let pas = match t_ {
                "haut" | "tab-arriere" => Some(-1),
                "bas" => Some(1),
                "page-haut" => Some(-(LISTE_LIGNES as i64)),
                "page-bas" => Some(LISTE_LIGNES as i64),
                _ => None,
            };
            if let Some(p) = pas {
                self.bouger(p);
                self.dessiner(false);
                return Geste::Continuer;
            }
            if t_ == "\t" {
                self.accepter_liste();
                self.dessiner(false);
                return Geste::Continuer;
            }
            if t_ == "echap" {
                self.fermer_liste();
                self.dessiner(false);
                return Geste::Continuer;
            }
        }
        match t_ {
            "ouvrir-liste" => {
                if !self.ouvrir_liste(false, false) {
                    self.ligne_aide = Contexte::new(&self.texte()).formulation();
                }
                self.dessiner(false);
                return Geste::Continuer;
            }
            "echap" => {
                self.dessiner(false);
                return Geste::Continuer;
            }
            "\r" | "\n" => {
                self.fermer_liste();
                self.ligne_aide.clear();
                self.dessiner(true);
                sortir("\n");
                return Geste::Ligne(self.texte());
            }
            "\x03" => {
                self.fermer_liste();
                self.ligne_aide.clear();
                self.dessiner(true);
                sortir(&format!("{}\n", gris("^C")));
                return Geste::Ligne(String::new());
            }
            "\x04" => {
                if self.texte.is_empty() {
                    self.dessiner(true);
                    sortir("\n");
                    return Geste::Fin;
                }
                t_ = "suppr";
            }
            _ => {}
        }
        let n = self.texte.len();
        match t_ {
            "\t" => {
                self.tabulation(1);
                garder_cycle = true;
            }
            "tab-arriere" => {
                self.tabulation(-1);
                garder_cycle = true;
            }
            "\x7f" | "\x08" => {
                if self.pos > 0 {
                    self.texte.remove(self.pos - 1);
                    self.pos -= 1;
                }
            }
            "suppr" => {
                if self.pos < n {
                    self.texte.remove(self.pos);
                }
            }
            "gauche" => self.pos = self.pos.saturating_sub(1),
            "droite" => {
                if self.pos < n {
                    self.pos += 1;
                } else {
                    self.accepter_suite();
                }
            }
            "debut" => self.pos = 0,
            "fin" => {
                if self.pos == n {
                    self.accepter_suite();
                }
                self.pos = self.texte.len();
            }
            "mot-gauche" => self.pos = self.mot_avant(),
            "mot-droite" => {
                let mut p = self.pos;
                while p < n && self.texte[p] == ' ' {
                    p += 1;
                }
                while p < n && self.texte[p] != ' ' {
                    p += 1;
                }
                self.pos = p;
            }
            "haut" => {
                if self.indice > 0 {
                    if self.indice == self.historique.len() {
                        self.brouillon = self.texte.clone();
                    }
                    self.indice -= 1;
                    self.texte = self.historique[self.indice].chars().collect();
                    self.pos = self.texte.len();
                }
            }
            "bas" => {
                if self.indice < self.historique.len() {
                    self.indice += 1;
                    self.texte = if self.indice == self.historique.len() { self.brouillon.clone() } else { self.historique[self.indice].chars().collect() };
                    self.pos = self.texte.len();
                }
            }
            "\x0b" => self.texte.truncate(self.pos),
            "\x15" => {
                self.texte.drain(..self.pos);
                self.pos = 0;
            }
            "\x17" => {
                let p = self.mot_avant();
                self.texte.drain(p..self.pos);
                self.pos = p;
            }
            "\x0c" => {
                sortir("\x1b[H\x1b[2J");
                self.rangs = 0;
            }
            x => {
                let mut cs = x.chars();
                if let (Some(ch), None) = (cs.next(), cs.next()) {
                    if imprimable(ch) {
                        self.texte.insert(self.pos, ch);
                        self.pos += 1;
                    }
                }
            }
        }
        if !garder_cycle {
            self.cycle = None;
            self.ligne_aide.clear();
            // Taper ou effacer : la liste suit le mot ; se déplacer la ferme.
            let tape = { let mut cs = t_.chars(); matches!((cs.next(), cs.next()), (Some(ch), None) if imprimable(ch)) };
            if tape || matches!(t_, "\x7f" | "\x08" | "\x17") {
                self.ouvrir_liste(true, true);
            } else {
                self.fermer_liste();
            }
        }
        self.dessiner(false);
        Geste::Continuer
    }
}

impl Default for Saisie {
    fn default() -> Self {
        Self::new()
    }
}

enum Geste {
    Continuer,
    Ligne(String),
    Fin,
}

/// Le nom montré d'un candidat : « Mes photos/ » plutôt que « a/b/Mes photos/ ».
fn nom_visible(n: &str) -> String {
    let v = n.trim_end_matches(' ');
    if v.ends_with('/') {
        let s = v.trim_end_matches('/');
        format!("{}/", s.rsplit('/').next().unwrap_or(s))
    } else {
        v.rsplit('/').next().unwrap_or(v).to_string()
    }
}

fn inserer_candidat(guillemet: &str, candidat: &str) -> String {
    if !guillemet.is_empty() {
        let fin_dossier = candidat.ends_with('/');
        let propre_ = candidat.trim_end_matches(' ');
        return format!("{guillemet}{propre_}{}", if fin_dossier { String::new() } else { format!("{guillemet} ") });
    }
    if candidat.starts_with(['"', '\'']) || candidat.contains('\\') {
        return format!("\"{}\" ", candidat.trim_end_matches(' '));
    }
    candidat.into()
}
