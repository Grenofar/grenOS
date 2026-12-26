//! grenos-presse-natif : l'historique du presse-papier, Win+V (todo G31 —
//! 18 novembre).
//!
//! Il tourne toute la session (lancé par grenos-session, relevé par
//! grenos-veilleur) : il écoute le presse-papier et garde les 25 derniers
//! éléments copiés : des textes, et depuis le 5 décembre des images (une
//! capture, une image copiée dans le navigateur) et des fichiers (copiés dans
//! le gestionnaire de fichiers, montrés par leur nom). Win+V lui envoie
//! SIGUSR1 (`grenos-presse`) ; il montre la liste au-dessus de la barre.
//!
//! Un fichier n'est gardé que par son adresse : s'il est déplacé ou effacé
//! entre-temps, le recoller ne donne rien, comme sous Windows.
//!
//! RIEN N'EST ÉCRIT SUR LE DISQUE. Un mot de passe copié depuis un
//! gestionnaire ne doit pas survivre à la session dans un fichier : la liste
//! vit en mémoire, et disparaît à la déconnexion.
//!
//! CE QU'IL NE FAIT PAS, et la fenêtre le dit : coller tout seul. Windows
//! colle l'élément choisi dans l'application d'avant ; il faudrait ici simuler
//! Ctrl+V, et l'image n'a pas d'outil pour ça. Choisir un élément le met dans
//! le presse-papier, et on colle avec Ctrl+V.

use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::rc::Rc;

use gtk::gdk_pixbuf::{InterpType, Pixbuf};
use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use natif::historique::{apercu, Gardable, Historique};
use natif::{classe, dire};

const LARGEUR: i32 = 420;
const HAUTEUR: i32 = 460;
// La place de la barre (ou du dock), air compris : natif::bande_basse.
fn hauteur_barre() -> i32 {
    natif::bande_basse()
}

const STYLE: &str = r#"
#presse { background-color: @fond; border: 1px solid @bord-clair; border-radius: 14px; }
#presse .entete { padding: 12px 14px 6px 14px; }
#presse list { background-color: transparent; }
#presse row { padding: 8px 12px; border-radius: 10px; margin: 2px 8px; }
#presse row:hover, #presse row:selected { background-color: @survol; }
#presse .pied { padding: 8px 14px 12px 14px; }
"#;

/// La cible par laquelle un gestionnaire de mots de passe dit « ne garde pas
/// ceci » aux historiques de presse-papier (convention de KDE, suivie par tous).
const SECRET: &str = "x-kde-passwordManagerHint";

/// La vignette d'une image copiée, au plus : elle tient dans une ligne.
const VIGNETTE_L: i32 = 360;
const VIGNETTE_H: i32 = 96;

/// Ce qu'on a copié.
#[derive(Clone)]
enum Element {
    Texte(String),
    /// L'image entière (pour la recoller) et son empreinte (pour la
    /// reconnaître quand elle revient du presse-papier).
    Image { image: Pixbuf, empreinte: u64 },
    /// Des fichiers ou des dossiers : leurs adresses `file://`.
    Fichiers(Vec<String>),
}

impl PartialEq for Element {
    fn eq(&self, autre: &Element) -> bool {
        match (self, autre) {
            (Element::Texte(a), Element::Texte(b)) => a == b,
            (Element::Image { empreinte: a, .. }, Element::Image { empreinte: b, .. }) => a == b,
            (Element::Fichiers(a), Element::Fichiers(b)) => a == b,
            _ => false,
        }
    }
}

impl Gardable for Element {
    fn gardable(&self) -> bool {
        match self {
            Element::Texte(t) => t.gardable(),
            Element::Image { image, .. } => image.width() > 0 && image.height() > 0,
            Element::Fichiers(f) => !f.is_empty(),
        }
    }
    fn lourd(&self) -> bool {
        matches!(self, Element::Image { .. })
    }
}

/// L'empreinte d'une image : sa taille et ses couleurs, sans la transparence
/// (le passage par le presse-papier peut l'ajouter ou l'enlever).
fn empreinte(image: &Pixbuf) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let (l, ht) = (image.width() as usize, image.height() as usize);
    let n = image.n_channels() as usize;
    let pas = image.rowstride() as usize;
    (l, ht).hash(&mut h);
    let octets = image.read_pixel_bytes();
    for y in 0..ht {
        let ligne = &octets[y * pas..];
        for x in 0..l {
            let p = x * n;
            if p + 3 <= ligne.len() {
                ligne[p..p + 3].hash(&mut h);
            }
        }
    }
    h.finish()
}

fn chemin(uri: &str) -> Option<PathBuf> {
    glib::filename_from_uri(uri).ok().map(|(p, _)| p)
}

fn nom(uri: &str) -> String {
    chemin(uri)
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| uri.to_string())
}

/// L'icône d'un fichier ou d'un dossier, d'après son nom.
fn icone(uri: &str) -> gtk::Image {
    let chemin = chemin(uri);
    let genre = match &chemin {
        Some(p) if p.is_dir() => "inode/directory".to_string(),
        Some(p) => gio::content_type_guess(Some(p), &[]).0.to_string(),
        None => "application/octet-stream".to_string(),
    };
    // Une seule image : sa vignette plutôt qu'une icône.
    if genre.starts_with("image/") {
        if let Some(p) = &chemin {
            let petit = std::fs::metadata(p).map(|m| m.len() < 40_000_000).unwrap_or(false);
            if petit {
                if let Ok(v) = Pixbuf::from_file_at_scale(p, 48, 48, true) {
                    return gtk::Image::from_pixbuf(Some(&v));
                }
            }
        }
    }
    gtk::Image::from_gicon(&gio::content_type_get_icon(&genre), gtk::IconSize::Dnd)
}

/// Une ligne de la liste.
fn ligne(element: &Element) -> gtk::Widget {
    match element {
        Element::Texte(texte) => {
            let l = gtk::Label::new(Some(&apercu(texte, 120)));
            l.set_xalign(0.0);
            l.set_line_wrap(true);
            l.set_lines(3);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            l.upcast()
        }
        Element::Image { image, .. } => {
            let (l, h) = (image.width(), image.height());
            let echelle = (VIGNETTE_L as f64 / l as f64).min(VIGNETTE_H as f64 / h as f64).min(1.0);
            let (vl, vh) = (((l as f64 * echelle) as i32).max(1), ((h as f64 * echelle) as i32).max(1));
            let colonne = gtk::Box::new(gtk::Orientation::Vertical, 4);
            let vignette = gtk::Image::from_pixbuf(image.scale_simple(vl, vh, InterpType::Bilinear).as_ref());
            vignette.set_halign(gtk::Align::Start);
            colonne.pack_start(&vignette, false, false, 0);
            let legende = gtk::Label::new(Some(&format!("Image · {l} × {h}")));
            legende.set_xalign(0.0);
            classe(&legende, "sous");
            colonne.pack_start(&legende, false, false, 0);
            colonne.upcast()
        }
        Element::Fichiers(uris) => {
            let rang = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            rang.pack_start(&icone(&uris[0]), false, false, 0);
            let noms: Vec<String> = uris.iter().map(|u| nom(u)).collect();
            let texte = if noms.len() == 1 {
                noms[0].clone()
            } else {
                format!("{} éléments : {}", noms.len(), noms.join(", "))
            };
            let colonne = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let l = gtk::Label::new(Some(&apercu(&texte, 120)));
            l.set_xalign(0.0);
            l.set_line_wrap(true);
            l.set_lines(2);
            l.set_ellipsize(gtk::pango::EllipsizeMode::End);
            colonne.pack_start(&l, false, false, 0);
            // Où ils sont : le dossier du premier.
            if let Some(dossier) = chemin(&uris[0]).and_then(|p| p.parent().map(|d| d.display().to_string())) {
                let o = gtk::Label::new(Some(&dossier));
                o.set_xalign(0.0);
                o.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
                classe(&o, "sous");
                colonne.pack_start(&o, false, false, 0);
            }
            rang.pack_start(&colonne, true, true, 0);
            rang.upcast()
        }
    }
}

struct Presse {
    historique: RefCell<Historique<Element>>,
    fenetre: gtk::Window,
    liste: gtk::ListBox,
    vide: gtk::Label,
    presse_papier: gtk::Clipboard,
    /// Nous venons de mettre cet élément dans le presse-papier : l'écoute ne
    /// doit pas le prendre pour une nouvelle copie.
    pose: RefCell<Option<Element>>,
}

impl Presse {
    fn nouveau() -> Rc<Presse> {
        let fenetre = gtk::Window::new(gtk::WindowType::Toplevel);
        fenetre.set_widget_name("presse");
        fenetre.set_title("Presse-papier");
        fenetre.set_decorated(false);
        fenetre.set_skip_taskbar_hint(true);
        fenetre.set_skip_pager_hint(true);
        fenetre.set_type_hint(gdk::WindowTypeHint::Utility);
        fenetre.set_keep_above(true);
        fenetre.set_size_request(LARGEUR, HAUTEUR);

        let colonne = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let entete = gtk::Label::new(Some("Presse-papier"));
        entete.set_xalign(0.0);
        classe(&entete, "entree-titre");
        classe(&entete, "entete");
        colonne.pack_start(&entete, false, false, 0);

        let defile = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        defile.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let liste = gtk::ListBox::new();
        liste.set_selection_mode(gtk::SelectionMode::Single);
        defile.add(&liste);
        colonne.pack_start(&defile, true, true, 0);

        let vide = gtk::Label::new(Some("Rien n'a encore été copié pendant cette session."));
        vide.set_line_wrap(true);
        classe(&vide, "sous");
        colonne.pack_start(&vide, false, false, 12);

        let pied = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        classe(&pied, "pied");
        let note = gtk::Label::new(Some("Entrée copie l'élément ; colle-le avec Ctrl+V."));
        note.set_xalign(0.0);
        note.set_line_wrap(true);
        classe(&note, "sous");
        pied.pack_start(&note, true, true, 0);
        let vider = gtk::Button::with_label("Tout effacer");
        classe(&vider, "discret");
        pied.pack_end(&vider, false, false, 0);
        colonne.pack_start(&pied, false, false, 0);
        fenetre.add(&colonne);

        let p = Rc::new(Presse {
            historique: RefCell::new(Historique::default()),
            fenetre,
            liste,
            vide,
            presse_papier: gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD),
            pose: RefCell::new(None),
        });

        let q = p.clone();
        vider.connect_clicked(move |_| {
            q.historique.borrow_mut().vider();
            q.remplir();
        });
        let q = p.clone();
        p.liste.connect_row_activated(move |_, rang| q.choisir(rang.index().max(0) as usize));
        let q = p.clone();
        p.fenetre.connect_key_press_event(move |_, ev| {
            if ev.keyval() == gdk::keys::constants::Escape {
                q.fenetre.hide();
                return glib::Propagation::Stop;
            }
            if ev.keyval() == gdk::keys::constants::Delete {
                if let Some(r) = q.liste.selected_row() {
                    q.historique.borrow_mut().retirer(r.index().max(0) as usize);
                    q.remplir();
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        let q = p.clone();
        p.fenetre.connect_focus_out_event(move |_, _| {
            q.fenetre.hide();
            glib::Propagation::Proceed
        });
        let q = p.clone();
        p.fenetre.connect_delete_event(move |_, _| {
            q.fenetre.hide();
            glib::Propagation::Stop
        });
        natif::arrondir(&p.fenetre);

        // L'écoute : chaque nouveau propriétaire du presse-papier. gtk-rs 0.18
        // ne génère pas `connect_owner_change` pour GtkClipboard (le signal
        // porte un GdkEventOwnerChange) : on s'y branche par son nom.
        //
        // On demande d'abord ce que la copie propose (TARGETS) : des fichiers
        // (le gestionnaire de fichiers offre aussi leurs chemins en texte :
        // les fichiers passent avant), sinon du texte, sinon une image (un
        // tableur offre une image de ses cellules à côté du texte : le texte
        // passe avant).
        let q = p.clone();
        p.presse_papier.connect_local("owner-change", false, move |_| {
            let r = q.clone();
            q.presse_papier.request_contents(&gdk::Atom::intern("TARGETS"), move |presse, cibles| {
                // Un secret copié depuis un gestionnaire de mots de passe
                // (KeePassXC, les navigateurs) le dit par cette cible : il se
                // colle, mais ne s'affiche pas en clair dans la liste.
                if cibles.targets().is_some_and(|c| c.iter().any(|a| a.name() == SECRET)) {
                    return;
                }
                let (uris, texte, image) =
                    (cibles.targets_include_uri(), cibles.targets_include_text(), cibles.targets_include_image(false));
                if uris {
                    let s = r.clone();
                    presse.request_uris(move |presse, liste| {
                        let liste: Vec<String> = liste.iter().map(|u| u.to_string()).collect();
                        if !liste.is_empty() && liste.iter().all(|u| u.starts_with("file://")) {
                            s.recevoir(Element::Fichiers(liste));
                        } else {
                            s.lire_texte(presse);
                        }
                    });
                } else if image && !texte {
                    let s = r.clone();
                    presse.request_image(move |_, image| {
                        if let Some(image) = image {
                            let e = empreinte(image);
                            s.recevoir(Element::Image { image: image.clone(), empreinte: e });
                        }
                    });
                } else {
                    r.lire_texte(presse);
                }
            });
            None
        });
        p
    }

    fn lire_texte(self: &Rc<Self>, presse: &gtk::Clipboard) {
        let r = self.clone();
        presse.request_text(move |_, texte| {
            if let Some(texte) = texte {
                r.recevoir(Element::Texte(texte.to_string()));
            }
        });
    }

    fn recevoir(&self, element: Element) {
        if self.pose.borrow().as_ref() == Some(&element) {
            *self.pose.borrow_mut() = None;
            return;
        }
        if self.historique.borrow_mut().ajouter(&element) && self.fenetre.is_visible() {
            self.remplir();
        }
    }

    /// Met un élément dans le presse-papier, sous toutes les formes qu'on
    /// sait lui donner.
    fn poser(&self, element: &Element) {
        *self.pose.borrow_mut() = Some(element.clone());
        match element {
            Element::Texte(texte) => self.presse_papier.set_text(texte),
            Element::Image { image, .. } => self.presse_papier.set_image(image),
            Element::Fichiers(uris) => {
                // Les fichiers, comme les copie un gestionnaire de fichiers :
                // PCManFM, Nautilus et Thunar lisent « x-special/gnome-copied-
                // files », les autres « text/uri-list », et un champ de texte
                // reçoit les chemins.
                let cibles = [
                    gtk::TargetEntry::new("x-special/gnome-copied-files", gtk::TargetFlags::empty(), 0),
                    gtk::TargetEntry::new("text/uri-list", gtk::TargetFlags::empty(), 1),
                    gtk::TargetEntry::new("UTF8_STRING", gtk::TargetFlags::empty(), 2),
                    gtk::TargetEntry::new("text/plain;charset=utf-8", gtk::TargetFlags::empty(), 2),
                    gtk::TargetEntry::new("text/plain", gtk::TargetFlags::empty(), 2),
                ];
                let uris = uris.clone();
                self.presse_papier.set_with_data(&cibles, move |_, donnees, info| match info {
                    0 => {
                        let texte = format!("copy\n{}", uris.join("\n"));
                        donnees.set(&donnees.target(), 8, texte.as_bytes());
                    }
                    1 => {
                        let liste: Vec<&str> = uris.iter().map(|u| u.as_str()).collect();
                        donnees.set_uris(&liste);
                    }
                    _ => {
                        let chemins: Vec<String> =
                            uris.iter().map(|u| chemin(u).map(|p| p.display().to_string()).unwrap_or_else(|| u.clone())).collect();
                        donnees.set_text(&chemins.join("\n"));
                    }
                });
            }
        }
    }

    fn remplir(&self) {
        for enfant in self.liste.children() {
            self.liste.remove(&enfant);
        }
        let h = self.historique.borrow();
        for element in h.elements() {
            self.liste.add(&ligne(element));
        }
        self.vide.set_visible(h.elements().is_empty());
        self.liste.show_all();
        if let Some(premier) = self.liste.row_at_index(0) {
            self.liste.select_row(Some(&premier));
            premier.grab_focus();
        }
    }

    fn choisir(&self, rang: usize) {
        let Some(element) = self.historique.borrow().elements().get(rang).cloned() else { return };
        self.poser(&element);
        // L'élément choisi remonte en tête, comme une nouvelle copie.
        self.historique.borrow_mut().ajouter(&element);
        self.fenetre.hide();
        dire("presse : element copie depuis l historique");
    }

    fn montrer(&self) {
        if self.fenetre.is_visible() {
            self.fenetre.hide();
            return;
        }
        self.remplir();
        // Sur l'écran principal, là où est la barre (plusieurs écrans).
        let (ox, oy, l, h) = natif::ecran_principal();
        // Au-dessus de la barre, au centre : là où le regard est quand on
        // vient de taper Win+V.
        self.fenetre.move_(ox + ((l - LARGEUR) / 2).max(8), oy + (h - hauteur_barre() - HAUTEUR - 12).max(8));
        self.fenetre.show_all();
        self.vide.set_visible(self.historique.borrow().elements().is_empty());
        self.fenetre.present();
        dire(&format!("presse : historique ouvert, {} element(s)", self.historique.borrow().elements().len()));
    }
}

fn main() {
    if gtk::init().is_err() {
        eprintln!("grenos-presse-natif : pas d'écran X");
        std::process::exit(1);
    }
    natif::nommer("grenos-presse");
    let style = natif::Style::poser(STYLE);
    let presse = Presse::nouveau();
    let p = presse.clone();
    // Repeindre à chaque ouverture : le thème a pu changer depuis (jour,
    // nuit, accent), et grenos-theme ne prévient que la barre.
    natif::sur_signal(natif::SIGUSR1, move || {
        style.repeindre();
        p.montrer();
    });
    dire("presse : historique pret (en memoire seulement)");
    gtk::main();
}
