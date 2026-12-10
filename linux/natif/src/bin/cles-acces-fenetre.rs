//! /usr/lib/grenos/grenos-cles-acces-fenetre : « Ce PC » ou « Un téléphone ou
//! une tablette » (en Rust le 10 décembre).
//!
//! Ouverte par grenos-cles-acces quand un site demande une clé d'accès, comme
//! la fenêtre de Windows Hello. Elle lit la question en JSON sur son entrée,
//! et écrit le choix en JSON sur sa sortie :
//!
//! ```text
//! {"choix": "pc", "cle": 0, "uv": true}       la personne a confirmé ici
//! {"choix": "telephone", "reponse": "<hex>"}  la réponse CTAP2 du téléphone
//! {"choix": "annuler"}
//! ```
//!
//! « Ce PC » demande le mot de passe du compte (vérifié par unix_chkpwd,
//! comme l'écran de verrouillage) ; un compte sans mot de passe confirme d'un
//! clic. « Téléphone » affiche le QR code, écoute le Bluetooth (BlueZ, par
//! GIO), et passe la demande au téléphone (outils::hybride) par une
//! connexion TLS de GIO.
//!
//! Essai sans navigateur :
//! echo '{"genre":"mc","site":"exemple.org","compte":"lea","pc":true,"cles":[],"requete":""}' \
//!     | /usr/lib/grenos/grenos-cles-acces-fenetre

use std::cell::RefCell;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gio, glib};
use outils::hybride::{self, Session};
use serde_json::{json, Value};

const CHKPWD: &str = "/usr/sbin/unix_chkpwd";

const STYLE: &str = "
.qr { background-color: #ffffff; border-radius: 12px; }
.choix-cle { padding: 14px 16px; }
.choix-cle .sous { font-size: 13px; }
";

fn compte() -> String {
    // SAFETY: getpwuid rend une structure statique, lue aussitôt.
    unsafe {
        let p = libc::getpwuid(libc::getuid());
        if p.is_null() {
            return std::env::var("USER").unwrap_or_default();
        }
        std::ffi::CStr::from_ptr((*p).pw_name).to_string_lossy().into_owned()
    }
}

fn mot_de_passe_juste(texte: &str) -> bool {
    let Ok(mut p) = Command::new(CHKPWD).args([compte().as_str(), "nullok"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    if let Some(mut e) = p.stdin.take() {
        let _ = e.write_all(texte.as_bytes());
        let _ = e.write_all(&[0]);
    }
    for _ in 0..150 {
        match p.try_wait() {
            Ok(Some(s)) => return s.success(),
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => return false,
        }
    }
    let _ = p.kill();
    false
}

fn titre(texte: &str, sous_texte: &str) -> gtk::Box {
    let boite = gtk::Box::new(gtk::Orientation::Vertical, 6);
    let e = gtk::Label::new(Some(texte));
    e.set_xalign(0.0);
    natif::classe(&e, "titre");
    boite.pack_start(&e, false, false, 0);
    if !sous_texte.is_empty() {
        let s = gtk::Label::new(Some(sous_texte));
        s.set_xalign(0.0);
        s.set_line_wrap(true);
        natif::classe(&s, "sous");
        boite.pack_start(&s, false, false, 0);
    }
    boite
}

fn bouton(texte: &str, genre: &str, action: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::with_label(texte);
    for c in genre.split_whitespace() {
        natif::classe(&b, c);
    }
    b.connect_clicked(move |_| action());
    b
}

// ---- Le Bluetooth, par BlueZ ---------------------------------------------------

struct Bluetooth {
    bus: gio::DBusConnection,
    adaptateur: String,
    abonnements: Vec<gio::SignalSubscriptionId>,
}

fn appeler(bus: &gio::DBusConnection, chemin: &str, interface: &str, methode: &str, args: Option<&glib::Variant>) -> Result<glib::Variant, glib::Error> {
    bus.call_sync(Some("org.bluez"), chemin, interface, methode, args, None, gio::DBusCallFlags::NONE, 10000, gio::Cancellable::NONE)
}

/// La valeur d'une clé dans un dictionnaire D-Bus (a{sv}, a{sa{sv}}…),
/// sortie de sa boîte « v » s'il y en a une.
fn chercher(dictionnaire: &glib::Variant, cle: &str) -> Option<glib::Variant> {
    (0..dictionnaire.n_children()).map(|i| dictionnaire.child_value(i)).find(|e| e.child_value(0).str() == Some(cle)).map(|e| deballer(e.child_value(1)))
}

fn deballer(v: glib::Variant) -> glib::Variant {
    if v.type_() == glib::VariantTy::VARIANT { v.as_variant().unwrap_or(v) } else { v }
}

/// Les ServiceData d'un dictionnaire de propriétés BlueZ : (uuid, octets).
fn donnees_de_service(proprietes: &glib::Variant) -> Vec<(String, Vec<u8>)> {
    let Some(d) = chercher(proprietes, "ServiceData") else { return Vec::new() };
    (0..d.n_children()).filter_map(|i| {
        let e = d.child_value(i);
        let uuid = e.child_value(0).str()?.to_lowercase();
        let valeur = deballer(e.child_value(1));
        Some((uuid, valeur.get::<Vec<u8>>()?))
    }).collect()
}

// ---- La fenêtre ----------------------------------------------------------------

struct Fenetre {
    q: Value,
    pile: gtk::Stack,
    rendu: RefCell<Value>,
    fini: std::cell::Cell<bool>,
    session: RefCell<Option<Session>>,
    matrice: RefCell<Option<(usize, Vec<bool>)>>,
    dessin: gtk::DrawingArea,
    etat_tel: gtk::Label,
    bluetooth: RefCell<Option<Bluetooth>>,
    champ: gtk::Entry,
    erreur_pc: gtk::Label,
    liste: RefCell<Vec<gtk::RadioButton>>,
    protege: bool,
}

type F = Rc<Fenetre>;

fn terminer(f: &F, rendu: Value) {
    if f.fini.replace(true) {
        return;
    }
    *f.rendu.borrow_mut() = rendu;
    arreter_bluetooth(f);
    gtk::main_quit();
}

fn annuler(f: &F) {
    terminer(f, json!({"choix": "annuler"}));
}

fn gros_choix(icone: &str, titre_: &str, texte: &str, action: impl Fn() + 'static) -> gtk::Button {
    let b = gtk::Button::new();
    natif::classe(&b, "choix-cle");
    let rangee = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    if let Some(image) = natif::image_de(&[icone], 32) {
        rangee.pack_start(&image, false, false, 0);
    }
    let textes = titre(titre_, texte);
    if let Some(premier) = textes.children().first() {
        premier.style_context().remove_class("titre");
    }
    rangee.pack_start(&textes, true, true, 0);
    b.add(&rangee);
    b.connect_clicked(move |_| action());
    b
}

fn page_choix(f: &F) -> gtk::Box {
    let boite = gtk::Box::new(gtk::Orientation::Vertical, 10);
    if f.q["pc"].as_bool() == Some(true) {
        let texte = if f.q["genre"] == "mc" { "La clé reste sur ce PC, protégée par le mot de passe de ta session." } else { "Avec une clé d'accès gardée sur ce PC." };
        let f2 = f.clone();
        boite.pack_start(&gros_choix("computer", "Ce PC", texte, move || aller_pc(&f2)), false, false, 0);
    }
    let f2 = f.clone();
    boite.pack_start(&gros_choix("phone", "Un téléphone ou une tablette", "Scanne un QR code avec l'appareil photo de ton téléphone (Android ou iPhone).", move || aller_telephone(&f2)), false, false, 0);
    let f2 = f.clone();
    boite.pack_start(&bouton("Annuler", "discret", move || annuler(&f2)), false, false, 4);
    boite
}

fn page_pc(f: &F) -> gtk::Box {
    let boite = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let cles = f.q["cles"].as_array().cloned().unwrap_or_default();
    let nom_de = |c: &Value| {
        let (affiche, nom) = (c["affiche"].as_str().unwrap_or(""), c["nom"].as_str().unwrap_or(""));
        if !affiche.is_empty() && !nom.is_empty() && affiche != nom {
            format!("{affiche} ({nom})")
        } else if !affiche.is_empty() {
            affiche.to_string()
        } else {
            nom.to_string()
        }
    };
    if cles.len() > 1 {
        let l = gtk::Label::new(Some("Quel compte ?"));
        l.set_xalign(0.0);
        boite.pack_start(&l, false, false, 0);
        let mut groupe: Option<gtk::RadioButton> = None;
        for c in &cles {
            let mut nom = nom_de(c);
            if nom.is_empty() {
                nom = "Compte sans nom".into();
            }
            let r = match &groupe {
                Some(g) => gtk::RadioButton::with_label_from_widget(g, &nom),
                None => gtk::RadioButton::with_label(&nom),
            };
            groupe.get_or_insert_with(|| r.clone());
            f.liste.borrow_mut().push(r.clone());
            boite.pack_start(&r, false, false, 0);
        }
    } else if let Some(c) = cles.first() {
        let nom = nom_de(c);
        if !nom.is_empty() {
            let l = gtk::Label::new(Some(&format!("Compte : {nom}")));
            l.set_xalign(0.0);
            boite.pack_start(&l, false, false, 0);
        }
    }
    let f2 = f.clone();
    f.champ.connect_activate(move |_| confirmer_pc(&f2));
    if f.protege {
        boite.pack_start(&f.champ, false, false, 0);
    } else {
        let l = gtk::Label::new(Some("Ta session n'a pas de mot de passe : confirme d'un clic."));
        l.set_xalign(0.0);
        l.set_line_wrap(true);
        boite.pack_start(&l, false, false, 0);
    }
    boite.pack_start(&f.erreur_pc, false, false, 0);
    let rangee = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let f2 = f.clone();
    rangee.pack_end(&bouton("Continuer", "principal", move || confirmer_pc(&f2)), false, false, 0);
    let f2 = f.clone();
    rangee.pack_end(&bouton("Autres choix", "discret", move || f2.pile.set_visible_child_name("choix")), false, false, 0);
    boite.pack_start(&rangee, false, false, 4);
    boite
}

fn page_telephone(f: &F) -> gtk::Box {
    let boite = gtk::Box::new(gtk::Orientation::Vertical, 12);
    f.dessin.set_size_request(260, 260);
    f.dessin.set_halign(gtk::Align::Center);
    natif::classe(&f.dessin, "qr");
    let f2 = f.clone();
    f.dessin.connect_draw(move |zone, cr| {
        let (l, h) = (zone.allocated_width(), zone.allocated_height());
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.rectangle(0.0, 0.0, l as f64, h as f64);
        let _ = cr.fill();
        if let Some((n, points)) = f2.matrice.borrow().as_ref() {
            let pas = l.min(h) / *n as i32;
            let (x0, y0) = ((l - pas * *n as i32) / 2, (h - pas * *n as i32) / 2);
            cr.set_source_rgb(0.0, 0.0, 0.0);
            for (i, &noir) in points.iter().enumerate() {
                if noir {
                    cr.rectangle((x0 + (i % n) as i32 * pas) as f64, (y0 + (i / n) as i32 * pas) as f64, pas as f64, pas as f64);
                }
            }
            let _ = cr.fill();
        }
        glib::Propagation::Stop
    });
    boite.pack_start(&f.dessin, false, false, 0);
    f.etat_tel.set_line_wrap(true);
    f.etat_tel.set_justify(gtk::Justification::Center);
    f.etat_tel.set_max_width_chars(48);
    boite.pack_start(&f.etat_tel, false, false, 0);
    let rangee = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    rangee.set_halign(gtk::Align::Center);
    if f.q["pc"].as_bool() == Some(true) {
        let f2 = f.clone();
        rangee.pack_start(&bouton("Retour", "discret", move || retour_du_telephone(&f2)), false, false, 0);
    }
    let f2 = f.clone();
    rangee.pack_start(&bouton("Annuler", "discret", move || annuler(&f2)), false, false, 0);
    boite.pack_start(&rangee, false, false, 0);
    boite
}

fn aller_pc(f: &F) {
    f.pile.set_visible_child_name("pc");
    if f.protege {
        f.champ.grab_focus();
    }
}

fn confirmer_pc(f: &F) {
    let index = f.liste.borrow().iter().position(|r| r.is_active()).unwrap_or(0);
    if f.protege {
        if !mot_de_passe_juste(&f.champ.text()) {
            f.champ.set_text("");
            f.erreur_pc.set_text("Mot de passe incorrect.");
            return;
        }
        terminer(f, json!({"choix": "pc", "cle": index, "uv": true}));
    } else {
        terminer(f, json!({"choix": "pc", "cle": index, "uv": false}));
    }
}

/// Le QR code, en modules noirs et blancs, avec une marge de 2 modules.
fn matrice_qr(texte: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::with_error_correction_level(texte.as_bytes(), qrcode::EcLevel::L).ok()?;
    let n = code.width();
    let marge = 2;
    let cote = n + 2 * marge;
    let mut points = vec![false; cote * cote];
    for (i, couleur) in code.to_colors().iter().enumerate() {
        points[(i / n + marge) * cote + i % n + marge] = *couleur == qrcode::Color::Dark;
    }
    Some((cote, points))
}

fn aller_telephone(f: &F) {
    f.pile.set_visible_child_name("telephone");
    if f.session.borrow().is_some() {
        return;
    }
    let session = Session::new(f.q["genre"].as_str().unwrap_or("ga"));
    *f.matrice.borrow_mut() = matrice_qr(&session.texte_qr());
    *f.session.borrow_mut() = Some(session);
    f.dessin.queue_draw();
    f.etat_tel.set_text("Ouvre l'appareil photo de ton téléphone et vise ce code. Garde le téléphone près du PC : le Bluetooth vérifie qu'il est à côté.");
    if let Err(e) = ecouter_bluetooth(f) {
        f.etat_tel.set_text(&e);
    }
}

fn retour_du_telephone(f: &F) {
    arreter_bluetooth(f);
    *f.session.borrow_mut() = None;
    *f.matrice.borrow_mut() = None;
    f.pile.set_visible_child_name("choix");
}

/// Écoute les annonces du téléphone par BlueZ.
fn ecouter_bluetooth(f: &F) -> Result<(), String> {
    let muet = "Le Bluetooth ne répond pas. Il faut le Bluetooth pour utiliser un téléphone.".to_string();
    let bus = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE).map_err(|_| muet.clone())?;
    let objets = appeler(&bus, "/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", None).map_err(|_| muet)?;
    let objets = objets.child_value(0);
    let adaptateur = (0..objets.n_children()).map(|i| objets.child_value(i)).find(|e| chercher(&e.child_value(1), "org.bluez.Adapter1").is_some())
        .and_then(|e| e.child_value(0).str().map(String::from))
        .ok_or("Ce PC n'a pas de Bluetooth : il en faut un pour vérifier que le téléphone est à côté.")?;
    let allume = appeler(&bus, &adaptateur, "org.freedesktop.DBus.Properties", "Get", Some(&("org.bluez.Adapter1", "Powered").to_variant()))
        .ok().map(|v| deballer(v.child_value(0))).and_then(|v| v.get::<bool>()).unwrap_or(false);
    if !allume && appeler(&bus, &adaptateur, "org.freedesktop.DBus.Properties", "Set", Some(&("org.bluez.Adapter1", "Powered", true.to_variant()).to_variant())).is_err() {
        return Err("Le Bluetooth est éteint. Allume-le (Connexions › Bluetooth), puis réessaie.".into());
    }
    let filtre = glib::VariantDict::new(None);
    filtre.insert_value("Transport", &"le".to_variant());
    filtre.insert_value("DuplicateData", &true.to_variant());
    let _ = appeler(&bus, &adaptateur, "org.bluez.Adapter1", "SetDiscoveryFilter", Some(&glib::Variant::tuple_from_iter([filtre.end()])));
    let mut abonnements = Vec::new();
    let f2 = f.clone();
    abonnements.push(bus.signal_subscribe(Some("org.bluez"), Some("org.freedesktop.DBus.ObjectManager"), Some("InterfacesAdded"), None, None, gio::DBusSignalFlags::NONE, move |_, _, _, _, _, p| {
        if let Some(appareil) = chercher(&p.child_value(1), "org.bluez.Device1") {
            annonce(&f2, donnees_de_service(&appareil));
        }
    }));
    let f2 = f.clone();
    abonnements.push(bus.signal_subscribe(Some("org.bluez"), Some("org.freedesktop.DBus.Properties"), Some("PropertiesChanged"), None, Some("org.bluez.Device1"), gio::DBusSignalFlags::NONE, move |_, _, _, _, _, p| {
        annonce(&f2, donnees_de_service(&p.child_value(1)));
    }));
    if let Err(e) = appeler(&bus, &adaptateur, "org.bluez.Adapter1", "StartDiscovery", None) {
        if !e.message().contains("InProgress") {
            for a in abonnements {
                bus.signal_unsubscribe(a);
            }
            return Err(format!("Le Bluetooth refuse de chercher ({}).", e.message()));
        }
    }
    *f.bluetooth.borrow_mut() = Some(Bluetooth { bus, adaptateur, abonnements });
    Ok(())
}

fn arreter_bluetooth(f: &F) {
    if let Some(b) = f.bluetooth.borrow_mut().take() {
        for a in b.abonnements {
            b.bus.signal_unsubscribe(a);
        }
        let _ = appeler(&b.bus, &b.adaptateur, "org.bluez.Adapter1", "StopDiscovery", None);
    }
}

fn annonce(f: &F, donnees: Vec<(String, Vec<u8>)>) {
    let trouvee = {
        let mut s = f.session.borrow_mut();
        let Some(session) = s.as_mut() else { return };
        if session.annonce.is_some() {
            return;
        }
        donnees.iter().any(|(uuid, valeur)| (uuid == hybride::UUID_FIDO || uuid == hybride::UUID_GOOGLE) && session.essayer_annonce(valeur))
    };
    if !trouvee {
        return;
    }
    // La fenêtre se ferme au retour : le signal ne doit plus rien appeler.
    let f2 = f.clone();
    glib::idle_add_local_once(move || {
        arreter_bluetooth(&f2);
        f2.etat_tel.set_text("Téléphone trouvé. Suis les indications sur son écran…");
        transmettre(&f2);
    });
}

/// Une connexion TLS de GIO (glib-networking), lue et écrite comme un flux.
struct Flux {
    _connexion: gio::SocketConnection,
    lire: gio::InputStreamRead<gio::InputStream>,
    ecrire: gio::OutputStreamWrite<gio::OutputStream>,
}

impl Read for Flux {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        self.lire.read(b)
    }
}

impl Write for Flux {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.ecrire.write(b)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.ecrire.flush()
    }
}

fn connecter(hote: &str) -> Result<Flux, String> {
    let client = gio::SocketClient::new();
    client.set_tls(true);
    client.set_timeout(20);
    let c = client.connect_to_host(hote, 443, gio::Cancellable::NONE).map_err(|e| format!("serveur de tunnel injoignable : {}", e.message()))?;
    let lire = c.input_stream().into_read();
    let ecrire = c.output_stream().into_write();
    Ok(Flux { _connexion: c, lire, ecrire })
}

fn transmettre(f: &F) {
    let Some(session) = f.session.borrow_mut().take() else { return };
    let requete = outils::cles_acces::dehex(f.q["requete"].as_str().unwrap_or("")).unwrap_or_default();
    let (envoi, reception) = mpsc::channel::<Result<Vec<u8>, String>>();
    std::thread::spawn(move || {
        let r = session.chemin().ok_or_else(|| "aucun téléphone".to_string())
            .and_then(|(hote, _)| connecter(&hote))
            .and_then(|flux| session.transmettre(flux, &requete));
        let _ = envoi.send(r);
    });
    let f2 = f.clone();
    glib::timeout_add_local(Duration::from_millis(50), move || match reception.try_recv() {
        Ok(Ok(reponse)) => {
            let hex: String = reponse.iter().map(|b| format!("{b:02x}")).collect();
            terminer(&f2, json!({"choix": "telephone", "reponse": hex}));
            glib::ControlFlow::Break
        }
        Ok(Err(raison)) => {
            // Un QR code ne sert qu'une fois : on en dessine un neuf.
            aller_telephone(&f2);
            f2.etat_tel.set_text(&format!("Le téléphone n'a pas pu répondre ({raison}). Un nouveau code est affiché : vise-le de nouveau, ou ferme cette fenêtre."));
            glib::ControlFlow::Break
        }
        Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
    });
}

/// Openbox empêche le vol de focus : la fenêtre doit le demander elle-même,
/// sinon le mot de passe se taperait dans le navigateur.
fn prendre_le_focus(cadre: &gtk::Window) {
    match cadre.window().and_then(|w| w.downcast::<gdkx11::X11Window>().ok()) {
        Some(w) => {
            let heure = gdkx11::functions::x11_get_server_time(&w);
            w.upcast_ref::<gtk::gdk::Window>().focus(heure)
        }
        None => cadre.present(),
    }
}

fn main() {
    let mut texte = String::new();
    let _ = std::io::stdin().read_to_string(&mut texte);
    let q: Value = serde_json::from_str(if texte.trim().is_empty() { "{}" } else { &texte }).unwrap_or(json!({}));
    if gtk::init().is_err() {
        println!("{}", json!({"choix": "annuler"}));
        return;
    }
    let _style = natif::Style::poser(STYLE);
    let cadre = gtk::Window::new(gtk::WindowType::Toplevel);
    cadre.set_title("Clé d'accès");
    cadre.set_default_size(460, -1);
    cadre.set_position(gtk::WindowPosition::CenterAlways);
    cadre.set_keep_above(true);
    cadre.set_resizable(false);
    cadre.set_icon_name(Some("dialog-password"));
    let pile = gtk::Stack::new();
    pile.set_transition_type(gtk::StackTransitionType::Crossfade);
    // Chaque page à sa hauteur : le QR code ne doit pas laisser un grand vide
    // sous le champ du mot de passe.
    pile.set_vhomogeneous(false);
    let champ = gtk::Entry::new();
    champ.set_visibility(false);
    champ.set_placeholder_text(Some("Mot de passe de ta session"));
    let erreur_pc = gtk::Label::new(Some(""));
    erreur_pc.set_xalign(0.0);
    natif::classe(&erreur_pc, "erreur");
    let f: F = Rc::new(Fenetre {
        q, pile: pile.clone(), rendu: RefCell::new(json!({"choix": "annuler"})), fini: Default::default(),
        session: RefCell::new(None), matrice: RefCell::new(None), dessin: gtk::DrawingArea::new(), etat_tel: gtk::Label::new(Some("")),
        bluetooth: RefCell::new(None), champ, erreur_pc, liste: RefCell::new(Vec::new()), protege: !mot_de_passe_juste(""),
    });
    {
        let f2 = f.clone();
        cadre.connect_delete_event(move |_, _| {
            annuler(&f2);
            glib::Propagation::Stop
        });
        let c2 = cadre.clone();
        pile.connect_visible_child_notify(move |_| c2.resize(460, 1));
    }
    let boite = gtk::Box::new(gtk::Orientation::Vertical, 16);
    boite.set_border_width(22);
    let site = f.q["site"].as_str().unwrap_or("");
    let sous = if f.q["genre"] == "mc" {
        let pour = f.q["compte"].as_str().filter(|c| !c.is_empty()).map(|c| format!(" pour « {c} »")).unwrap_or_default();
        format!("{site} veut créer une clé d'accès{pour}. Où la garder ?")
    } else {
        format!("{site} demande une clé d'accès pour te connecter.")
    };
    boite.pack_start(&titre("Clé d'accès", &sous), false, false, 0);
    boite.pack_start(&pile, false, false, 0);
    cadre.add(&boite);
    pile.add_named(&page_choix(&f), "choix");
    pile.add_named(&page_pc(&f), "pc");
    pile.add_named(&page_telephone(&f), "telephone");
    cadre.show_all();
    // Comme Windows Hello : une connexion qu'une clé de ce PC peut faire
    // demande tout de suite le mot de passe (« Retour » mène au téléphone) ;
    // sans clé ici, c'est directement le QR code.
    if f.q["pc"].as_bool() != Some(true) {
        aller_telephone(&f);
    } else if f.q["genre"] == "ga" && f.q["cles"].as_array().is_some_and(|c| !c.is_empty()) {
        aller_pc(&f);
    }
    let c2 = cadre.clone();
    glib::idle_add_local_once(move || prendre_le_focus(&c2));
    gtk::main();
    let rendu = f.rendu.borrow().clone();
    print!("{rendu}");
    let _ = std::io::stdout().flush();
}

#[cfg(test)]
mod essais {
    #[test]
    fn le_qr_a_sa_marge() {
        let (cote, points) = super::matrice_qr("FIDO:/123456789").unwrap();
        assert_eq!(points.len(), cote * cote);
        assert!(!points[0] && !points[cote + 1]);
        assert!(points[2 * cote + 2], "le coin du motif de repérage est noir");
    }
}
