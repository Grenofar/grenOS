// grenOS Console — les réglages du PC, à la manette : Internet, Bluetooth,
// son, écran, applications à supprimer.
//
// Les commandes sont celles de Paramètres de grenOS (connexions.rs,
// desinstaller.rs, reglages.rs, ecran.rs) : le même réglage, des deux côtés.
// console.js fournit le cadre (lignes, questions, clavier) et appelle
// `contenu(section)` ; chaque section relit la machine quand on y entre.
"use strict";
window.creerParametres = function ({ ligne, interrupteur, dialogue, panneau, redessiner, toast, jeuOuvert, applicationRetiree }) {
  const { el, icone } = window.dessin;
  const { pont, clavier, entree } = window;
  const dit = (e) => String((e && e.message) || e);

  const SECTIONS = [
    ["internet", "Internet", "wifi"],
    ["bluetooth", "Bluetooth", "bluetooth"],
    ["son", "Son", "son"],
    ["ecran", "Écran", "ecran"],
    ["applications", "Applications", "grille"],
  ];

  // Ce qu'on a lu, et quand. null : jamais lu.
  const E = { internet: null, bluetooth: null, son: null, ecran: null, applications: null };
  const lu = {};
  const enLecture = new Map(); // section → la lecture en cours
  const enCours = new Map(); // clé d'une ligne → « Connexion… », « Suppression… »

  /** Relire la machine. Une lecture en cours a pu commencer avant le dernier
   *  geste : on l'attend, puis on relit. */
  async function relire(section) {
    while (enLecture.has(section)) await enLecture.get(section);
    const lecture = LIRE[section]().catch((e) => toast(dit(e)));
    enLecture.set(section, lecture);
    await lecture;
    enLecture.delete(section);
    lu[section] = Date.now();
    redessiner(section);
  }

  /** Une action sur une ligne : elle dit ce qu'elle fait, puis on relit. */
  async function agir(section, cle, texte, faire) {
    if (enCours.has(cle)) return null;
    enCours.set(cle, texte);
    redessiner(section);
    let r = null;
    try { r = await faire(); } finally { enCours.delete(cle); }
    await relire(section);
    return r;
  }

  const attendre = (texte = "Un instant…") => el("p.indice.reglages-attente", el("i.petite-roue"), texte);
  const fenetre = (cle, titre, texte, quoi) => ligne({ cle, titre, texte, droite: icone("bureau"), aide: "Ouvrir",
    faire: () => pont.appeler("console_reglage_ouvrir", { cle: quoi }).then((r) => { if (pont.SIMULE) toast(`Simulé : « ${titre} » s'ouvrirait.`, r && r.geste); }).catch((e) => toast(dit(e))) });

  // ------------------------------------------------------------- Internet
  const reseau = { liste: null, ancien: [] };

  async function lireInternet() {
    E.internet = await pont.appeler("connexions_etat", {});
    if (!E.internet.wifi_la || !E.internet.wifi_on) { reseau.liste = []; reseau.ancien = []; return; }
    redessiner("internet"); // l'état d'abord, la liste arrive ensuite
    reseau.liste = await pont.appeler("connexions_wifi_liste", {});
    const connus = await pont.appeler("connexions_wifi_enregistres", {}).catch(() => []);
    reseau.ancien = connus.filter((n) => !reseau.liste.some((r) => r.nom === n));
  }

  const barres = (force) => (force >= 70 ? 4 : force >= 50 ? 3 : force >= 30 ? 2 : 1);
  const signal = (force) => el("span.signal", { "data-n": barres(force), role: "img", "aria-label": `Signal : ${barres(force)} sur 4` }, el("i"), el("i"), el("i"), el("i"));

  function connecterWifi(r, motDePasse) {
    return agir("internet", `wifi-${r.nom}`, "Connexion…", async () => {
      try { toast(await pont.appeler("connexions_wifi_connecter", { nom: r.nom, motDePasse: motDePasse || "" })); }
      catch (e) {
        if (r.protege) demanderMotDePasse(r, dit(e)); else toast(dit(e));
      }
    });
  }

  function demanderMotDePasse(r, alerte) {
    clavier.ouvrir({
      titre: `Mot de passe de ${r.nom}`, indice: alerte ? `${alerte} Réessaie.` : "Écrit sous la box, en général", alerte: !!alerte, max: 63, secret: true,
      surValider: (v) => {
        if (v.length < 8) { demanderMotDePasse(r, "Il fait au moins 8 caractères."); return; }
        redessiner("internet", `wifi-${r.nom}`); // le cadre revient sur la ligne
        connecterWifi(r, v);
      },
      surFermer: () => redessiner("internet", `wifi-${r.nom}`),
    });
  }

  async function oublierWifi(nom, cle) {
    await agir("internet", cle, "Un instant…", () => pont.appeler("connexions_wifi_oublier", { nom }).then(toast, (e) => toast(dit(e))));
  }

  async function choisirWifi(r) {
    const cle = `wifi-${r.nom}`;
    if (enCours.has(cle)) return;
    if (!r.connecte && !r.connu) { if (r.protege) demanderMotDePasse(r); else connecterWifi(r); return; }
    const choix = await dialogue({ titre: r.nom, texte: r.connecte ? "Tu es connecté à ce réseau." : "Son mot de passe est déjà enregistré.",
      boutons: [r.connecte ? ["annuler", "Rester connecté", "principal"] : ["connecter", "Se connecter", "principal"],
        r.connecte ? ["deconnecter", "Se déconnecter"] : null,
        r.connu ? ["oublier", "Oublier ce réseau", "danger"] : null, r.connecte ? null : ["annuler", "Annuler"]].filter(Boolean) });
    if (choix === "connecter") connecterWifi(r);
    if (choix === "deconnecter") agir("internet", cle, "Déconnexion…", () => pont.appeler("connexions_wifi_deconnecter", { nom: r.nom }).then(toast, (e) => toast(dit(e))));
    if (choix === "oublier") oublierWifi(r.nom, cle);
  }

  function pageInternet() {
    const e = E.internet;
    if (!e) return [el("h2", "Internet"), attendre()];
    const liens = [];
    if (e.lien.connecte && e.lien.par !== "Wi-Fi") liens.push("Connecté par câble.");
    if (e.wifi_nom) liens.push(`Connecté au Wi-Fi « ${e.wifi_nom} ».`);
    return [
      el("h2", "Internet"),
      el("p.chapeau", liens.length ? liens.join(" ") : "Pas connecté à Internet."),
      e.wifi_la ? ligne({ cle: "wifi", titre: "Wi-Fi", texte: e.wifi_on ? "Activé." : "Désactivé.", droite: interrupteur(e.wifi_on), aide: e.wifi_on ? "Désactiver" : "Activer",
        faire: () => agir("internet", "wifi", "", () => pont.appeler("connexions_wifi_radio", { actif: !e.wifi_on }).then(() => new Promise((r) => setTimeout(r, 1500)))) })
        : el("p.indice", "Ce PC n'a pas de Wi-Fi : branche un câble, ou une clé Wi-Fi."),
      ...(!e.wifi_la || !e.wifi_on ? [] : reseau.liste === null ? [attendre("Recherche des réseaux…")] : [
        el("h3.reglages-groupe", "Réseaux à portée"),
        ...reseau.liste.map((r) => ligne({ cle: `wifi-${r.nom}`, titre: r.nom,
          texte: enCours.get(`wifi-${r.nom}`) || (r.connecte ? "Choisis-le pour te déconnecter." : r.connu ? "Enregistré" : r.protege ? "Protégé par un mot de passe" : "Ouvert, sans mot de passe"),
          droite: [r.connecte ? el("span.badge.ok", "Connecté") : r.protege && !r.connu ? icone("cadenas") : null, signal(r.force)], aide: r.connecte || r.connu ? "Choisir" : "Se connecter", faire: () => choisirWifi(r) })),
        reseau.liste.length ? null : el("p.indice", "Aucun réseau trouvé."),
        ligne({ cle: "wifi-chercher", titre: enLecture.has("internet") ? "Recherche…" : "Chercher encore", texte: "Relire les réseaux autour de toi.", droite: icone("loupe"), aide: "Chercher", faire: () => { if (enLecture.has("internet")) return; relire("internet"); redessiner("internet"); } }),
        ...(reseau.ancien.length ? [el("h3.reglages-groupe", "Enregistrés, pas à portée"),
          ...reseau.ancien.map((nom) => ligne({ cle: `ancien-${nom}`, titre: nom, texte: enCours.get(`ancien-${nom}`) || "Son mot de passe est gardé sur ce PC.", droite: icone("croix"), aide: "Oublier",
            faire: async () => {
              const choix = await dialogue({ titre: `Oublier ${nom} ?`, texte: "Il faudra retaper son mot de passe pour s'y reconnecter.", boutons: [["annuler", "Annuler", "principal"], ["oublier", "Oublier", "danger"]] });
              if (choix === "oublier") oublierWifi(nom, `ancien-${nom}`);
            } }))] : []),
      ]),
      el("div.separateur"),
      fenetre("reseau-avance", "Réglages avancés du réseau", "Réseau caché, adresse fixe, VPN : la fenêtre du bureau, avec le petit rond.", "reseau"),
    ];
  }

  // ------------------------------------------------------------ Bluetooth
  const PANNES = {
    absent: "Aucun adaptateur Bluetooth sur ce PC : une clé USB Bluetooth suffit.",
    coupe: "Le Bluetooth est coupé par un bouton ou une touche du PC.",
    bloque: "Le Bluetooth est bloqué par le système.",
    service: "Le Bluetooth de grenOS ne tourne pas.",
    pilote: "L'adaptateur est là, mais son pilote ne répond pas.",
  };
  const GENRES = { audio: "Son", clavier: "Clavier", souris: "Souris", manette: "Manette", telephone: "Téléphone", ordinateur: "Ordinateur" };
  const IMAGES = { audio: "son", manette: "manette", telephone: "info", ordinateur: "ecran" };

  async function lireBluetooth() {
    const e = await pont.appeler("connexions_etat", {});
    const b = { la: e.bt_la, on: e.bt_on, appareils: [], adaptateur: null, cherche: E.bluetooth ? E.bluetooth.cherche : false };
    if (!b.la) b.adaptateur = await pont.appeler("connexions_bt_adaptateur", {}).catch(() => null);
    if (b.on) b.appareils = await pont.appeler("connexions_bt_liste", {});
    E.bluetooth = b;
  }

  async function chercherBluetooth() {
    const b = E.bluetooth;
    if (!b || b.cherche) return;
    b.cherche = true;
    redessiner("bluetooth");
    // Dix secondes de recherche ; ce qui arrive se montre au fur et à mesure.
    const fini = pont.appeler("connexions_bt_chercher", {}).catch((e) => toast(dit(e))).then(() => true);
    while (!(await Promise.race([fini, new Promise((r) => setTimeout(() => r(false), 3000))]))) await relire("bluetooth");
    if (E.bluetooth) E.bluetooth.cherche = false;
    await relire("bluetooth");
  }

  const surAppareil = (a, commande, texte) => agir("bluetooth", `bt-${a.adresse}`, texte, () => pont.appeler(commande, { adresse: a.adresse, nom: a.nom }).then(toast, (e) => toast(dit(e))));

  async function choisirAppareil(a) {
    if (enCours.has(`bt-${a.adresse}`)) return;
    if (!a.apparie && !a.connecte) { surAppareil(a, "connexions_bt_lier", "Association…"); return; }
    const manette = a.genre === "manette" && a.connecte;
    const choix = await dialogue({ titre: a.nom, texte: manette ? "Si c'est la manette que tu tiens, elle s'arrêtera." : a.connecte ? "Connecté." : "Déjà associé à ce PC.", boutons: [
      a.connecte ? null : ["connexions_bt_lier", "Connecter", "principal"],
      a.connecte && a.son === "dispo" ? ["connexions_bt_sortie", "Le son par ici", "principal"] : null,
      a.connecte && a.micro === "dispo" ? ["connexions_bt_micro", "Utiliser son micro"] : null,
      manette ? ["annuler", "Annuler", "principal"] : null,
      a.connecte ? ["connexions_bt_delier", "Déconnecter"] : null,
      ["connexions_bt_oublier", "Oublier", "danger"],
      manette ? null : ["annuler", "Annuler"]].filter(Boolean) });
    const textes = { connexions_bt_lier: "Connexion…", connexions_bt_sortie: "Un instant…", connexions_bt_micro: "Un instant…", connexions_bt_delier: "Déconnexion…", connexions_bt_oublier: "Un instant…" };
    if (textes[choix]) surAppareil(a, choix, textes[choix]);
  }

  async function basculerBluetooth(b) {
    const manette = b.on && b.appareils.find((a) => a.connecte && a.genre === "manette");
    if (manette) {
      const choix = await dialogue({ titre: "Couper le Bluetooth ?", texte: `${manette.nom} est connectée par là : elle s'arrêtera. Il faudra une souris, un clavier ou un câble pour le rallumer.`, boutons: [["annuler", "Annuler", "principal"], ["couper", "Couper", "danger"]] });
      if (choix !== "couper") return;
    }
    agir("bluetooth", "bt", "", () => pont.appeler("connexions_bt_radio", { actif: !b.on }));
  }

  function pageBluetooth() {
    const b = E.bluetooth;
    if (!b) return [el("h2", "Bluetooth"), attendre()];
    if (!b.la) {
      const panne = (b.adaptateur && b.adaptateur.etat) || "absent";
      return [
        el("h2", "Bluetooth"),
        el("p.chapeau", PANNES[panne] || "Le Bluetooth ne marche pas pour l'instant."),
        panne === "absent" || panne === "coupe" ? ligne({ cle: "bt-relire", titre: "Regarder encore", texte: "Après avoir branché ou rallumé l'adaptateur.", droite: icone("loupe"), aide: "Regarder", faire: () => relire("bluetooth") })
          : ligne({ cle: "bt-reparer", titre: "Réparer le Bluetooth", texte: enCours.get("bt-reparer") || `Débloque l'adaptateur et remet son pilote${b.adaptateur && b.adaptateur.nom ? ` (${b.adaptateur.nom})` : ""}. Le mot de passe administrateur est demandé.`, droite: icone("eclair"), aide: "Réparer",
            faire: () => agir("bluetooth", "bt-reparer", "Réparation…", () => pont.appeler("connexions_bt_reparer", { tous: false }).then((t) => toast(t || "Réparé."), (e) => toast(dit(e)))) }),
      ];
    }
    const ligneAppareil = (a) => ligne({ cle: `bt-${a.adresse}`, gauche: icone(IMAGES[a.genre] || "bluetooth"), titre: a.nom,
      texte: enCours.get(`bt-${a.adresse}`) || [GENRES[a.genre], a.connecte ? (a.son === "ici" ? "le son sort par là" : null) : a.apparie ? "associé" : "à associer", a.micro === "ici" ? "micro utilisé" : null].filter(Boolean).join(" · "),
      droite: a.connecte ? el("span.badge.ok", "Connecté") : null, aide: a.apparie || a.connecte ? "Choisir" : "Associer", faire: () => choisirAppareil(a) });
    const miens = b.appareils.filter((a) => a.apparie || a.connecte);
    const autres = b.appareils.filter((a) => !a.apparie && !a.connecte);
    return [
      el("h2", "Bluetooth"),
      el("p.chapeau", "Manettes, casques, enceintes, claviers."),
      ligne({ cle: "bt", titre: "Bluetooth", texte: b.on ? "Activé." : "Désactivé.", droite: interrupteur(b.on), aide: b.on ? "Désactiver" : "Activer", faire: () => basculerBluetooth(b) }),
      ...(!b.on ? [] : [
        ligne({ cle: "bt-chercher", titre: b.cherche ? "Recherche en cours…" : "Ajouter un appareil", texte: "Mets-le d'abord en mode association : souvent, maintenir son bouton Bluetooth.", droite: b.cherche ? el("i.petite-roue") : icone("loupe"), aide: "Chercher", faire: chercherBluetooth }),
        ...(miens.length ? [el("h3.reglages-groupe", "Mes appareils"), ...miens.map(ligneAppareil)] : []),
        ...(autres.length ? [el("h3.reglages-groupe", "Trouvés autour"), ...autres.map(ligneAppareil)] : []),
      ]),
    ];
  }

  // ------------------------------------------------------------------ Son
  async function lireSon() { E.son = await pont.appeler("console_son", {}); }

  async function reglerSon(geste, valeur, cle) {
    try { E.son = await pont.appeler("console_son_regler", { geste, valeur: String(valeur) }); }
    catch (e) { toast(dit(e)); }
    redessiner("son", cle);
  }

  // Le volume suit le doigt tout de suite ; la machine reçoit la dernière valeur.
  let envoiVolume = null;
  function lancerVolume() {
    clearTimeout(envoiVolume);
    envoiVolume = setTimeout(() => pont.appeler("console_son_regler", { geste: "volume", valeur: String(E.son.volume) }).catch((e) => toast(dit(e))), 90);
  }

  function ligneVolume(s) {
    const barre = el("i", { style: `width:${Math.min(100, s.volume)}%` });
    const nombre = el("b.volume-nombre", `${s.volume} %`);
    const piste = el("span.volume-piste", barre);
    const poser = (v) => {
      E.son.volume = Math.max(0, Math.min(100, v));
      barre.style.width = `${E.son.volume}%`;
      nombre.textContent = `${E.son.volume} %`;
      n.setAttribute("aria-valuenow", E.son.volume);
      lancerVolume();
    };
    const n = ligne({ cle: "volume", titre: "Volume", texte: "Gauche et droite pour régler.", droite: [piste, nombre], aide: s.muet ? "Remettre le son" : "Couper le son",
      faire: (e) => {
        // À la souris : cliquer sur la barre va à cet endroit.
        const r = piste.getBoundingClientRect();
        if (e && e.detail && r.width && e.clientX >= r.left && e.clientX <= r.right) poser(Math.round((e.clientX - r.left) / r.width * 100));
        else reglerSon("muet", E.son.muet ? "non" : "oui", "volume");
      } });
    n.setAttribute("role", "slider");
    n.setAttribute("aria-valuemin", 0); n.setAttribute("aria-valuemax", 100); n.setAttribute("aria-valuenow", s.volume);
    n._glisser = (sens) => poser(Math.round((E.son.volume + sens * 5) / 5) * 5);
    return n;
  }

  function pageSon() {
    const s = E.son;
    if (!s) return [el("h2", "Son"), attendre()];
    const choix = (geste, liste, actuel, titre) => (liste.length ? [el("h3.reglages-groupe", titre), ...liste.map(([id, nom]) => ligne({ cle: `${geste}-${id}`, titre: nom, coche: id === actuel, aide: "Choisir", faire: () => reglerSon(geste, id, `${geste}-${id}`) }))] : []);
    return [
      el("h2", "Son"),
      ...(s.sorties.length ? [
        ligneVolume(s),
        ligne({ cle: "muet", titre: "Couper le son", texte: s.muet ? "Le son est coupé." : null, droite: interrupteur(s.muet), aide: s.muet ? "Remettre" : "Couper", faire: () => reglerSon("muet", s.muet ? "non" : "oui", "muet") }),
        ...choix("sortie", s.sorties, s.sortie, "Le son sort par"),
      ] : [el("p.indice", "Aucune sortie de son trouvée.")]),
      ...choix("micro", s.micros, s.micro, "Micro utilisé"),
      el("div.separateur"),
      fenetre("melangeur", "Volume de chaque application", "Le mélangeur du bureau, avec le petit rond.", "melangeur"),
    ];
  }

  // ---------------------------------------------------------------- Écran
  async function lireEcran() { E.ecran = await pont.appeler("console_ecrans", {}); }
  const fois = (taille) => taille.replace("x", " × ");
  const enHz = (brut) => Math.round(parseFloat(brut) || 0);
  const modeDe = (e) => e.modes.find((m) => m.taille === e.taille) || { taille: e.taille, taux: [] };

  /** Essayer, puis demander : sans réponse en 15 s, l'ancien réglage revient. */
  async function essayerEcran(e, taille, taux) {
    const avant = { nom: e.nom, taille: e.taille, brut: e.taux };
    const neuf = { nom: e.nom, taille, brut: taux.brut };
    try { await pont.appeler("console_ecran_essayer", neuf); }
    catch (x) { toast(dit(x)); return; }
    const choix = await dialogue({ titre: "Garder cet affichage ?", texte: `${fois(taille)} à ${taux.hz} images par seconde.`,
      boutons: [["annuler", "Revenir à l'ancien", "principal"], ["garder", "Garder"]], delai: { secondes: 15, cle: "annuler", texte: (n) => `Sans réponse, l'ancien réglage revient dans ${n} s.` } });
    if (choix === "garder") await pont.appeler("console_ecran_garder", neuf).then(() => toast("Affichage gardé."), (x) => toast(dit(x)));
    else await pont.appeler("console_ecran_essayer", avant).then(() => toast("L'ancien affichage est revenu."), (x) => toast(dit(x)));
    relire("ecran");
  }

  async function choisirDefinition(e) {
    const taille = await panneau({ titre: "Définition", texte: e.reference || e.nom, options: e.modes.map((m) => ({ cle: m.taille, titre: fois(m.taille), texte: m.taux.length ? `Jusqu'à ${m.taux[0].hz} images par seconde` : "", coche: m.taille === e.taille })) });
    if (!taille || taille === e.taille) return;
    const m = e.modes.find((x) => x.taille === taille);
    // La même fréquence si elle existe à cette définition, sinon la plus haute.
    const taux = m.taux.find((t) => t.hz === enHz(e.taux)) || m.taux[0];
    if (taux) essayerEcran(e, taille, taux);
  }

  async function choisirFrequence(e) {
    const m = modeDe(e);
    const brut = await panneau({ titre: "Images par seconde", texte: `En ${fois(m.taille)}`, options: m.taux.map((t) => ({ cle: t.brut, titre: `${t.hz} images par seconde`, coche: t.hz === enHz(e.taux) })) });
    const taux = m.taux.find((t) => t.brut === brut);
    if (taux && taux.hz !== enHz(e.taux)) essayerEcran(e, m.taille, taux);
  }

  function pageEcran() {
    if (!E.ecran) return [el("h2", "Écran"), attendre()];
    return [
      el("h2", "Écran"),
      el("p.chapeau", "Seulement ce que ton écran annonce. Un réglage qui ne s'affiche pas repart tout seul après 15 secondes."),
      ...(E.ecran.length ? [] : [el("p.indice", "Aucun écran à régler ici.")]),
      ...E.ecran.flatMap((e) => [
        E.ecran.length > 1 ? el("h3.reglages-groupe", `${e.reference || e.nom}${e.principal ? " · principal" : ""}`) : null,
        ligne({ cle: `def-${e.nom}`, titre: "Définition", texte: "Plus haute, l'image est plus fine ; plus basse, les jeux vont plus vite.", droite: el("b.valeur", fois(e.taille)), aide: "Changer", faire: () => choisirDefinition(e) }),
        ligne({ cle: `hz-${e.nom}`, titre: "Images par seconde", texte: modeDe(e).taux.length > 1 ? `Ton écran va jusqu'à ${modeDe(e).taux[0].hz} dans cette définition.` : "La seule que l'écran annonce dans cette définition.", droite: el("b.valeur", `${enHz(e.taux)}`), aide: "Changer", faire: () => choisirFrequence(e) }),
      ]),
    ];
  }

  // --------------------------------------------------------- Applications
  async function lireApplications() { E.applications = await pont.appeler("reglages_applications", {}); }
  // flatpak écrit « 412 MB », apt « 412 Mo » : la même unité partout.
  const taille = (a) => (a.taille || "").replace(/\b([kMGT])B\b/, (_, u) => `${u.toUpperCase()}o`);
  const cleAppli = (a) => `app-${a.source}-${a.installation}-${a.identifiant}`;

  async function supprimer(a) {
    const cle = cleAppli(a);
    if (enCours.has(cle)) return;
    const jeu = jeuOuvert();
    if (jeu && jeu.id === a.identifiant) { toast(`${a.nom} est ouvert : ferme-le d'abord.`); return; }
    const qui = { source: a.source, identifiant: a.identifiant, installation: a.installation };
    enCours.set(cle, "Un instant…");
    redessiner("applications");
    let v = null;
    try { v = await pont.appeler("reglages_desinstaller_apercu", qui); } catch (e) { v = { refus: dit(e) }; }
    enCours.delete(cle);
    redessiner("applications");
    if (v.refus) { await dialogue({ titre: `${a.nom} reste installée`, texte: v.refus, boutons: [["annuler", "D'accord", "principal"]] }); return; }
    const avec = (v.avec || []).length ? `Partiront aussi avec elle : ${v.avec.slice(0, 6).join(", ")}${v.avec.length > 6 ? ` et ${v.avec.length - 6} autres` : ""}.` : "";
    const choix = await dialogue({ titre: `Supprimer ${a.nom} ?`,
      texte: [a.taille ? `Libère ${taille(a)}.` : "", avec, v.donnees ? `Ses réglages et ses données${v.taille_donnees ? ` (${v.taille_donnees})` : ""} peuvent rester, si tu comptes la réinstaller.` : "", jeu ? `${jeu.nom} est ouvert : s'il en a besoin, il s'arrêtera.` : ""].filter(Boolean).join(" "),
      boutons: [["annuler", "Annuler", "principal"], ["supprimer", v.donnees ? "Supprimer, garder ses données" : "Supprimer", "danger"], v.donnees ? ["tout", "Supprimer avec ses données", "danger"] : null].filter(Boolean) });
    if (choix !== "supprimer" && choix !== "tout") return;
    entree.vibrer(60, 0.4);
    const r = await agir("applications", cle, "Suppression…", () => pont.appeler("reglages_desinstaller", { ...qui, donnees: choix === "tout" }).catch((e) => ({ souci: dit(e) })));
    if (!r) return;
    if (r.fait) { toast(`${a.nom} est supprimée.`); applicationRetiree(); }
    else await dialogue({ titre: `${a.nom} n'a pas été supprimée`, texte: (r.souci || "").replace(" Le détail est ci-dessous.", "") + (r.detail ? ` ${r.detail.split("\n").slice(-2).join(" ")}` : ""), boutons: [["annuler", "D'accord", "principal"]] });
  }

  function pageApplications() {
    const v = E.applications;
    if (!v) return [el("h2", "Applications"), attendre("Lecture des applications…")];
    const n = v.applications.length;
    return [
      el("h2", "Applications"),
      el("p.chapeau", `${n ? `${n} application${n > 1 ? "s" : ""} à toi. Choisis-en une pour la supprimer.` : "Aucune application ajoutée."} Celles de grenOS n'y sont pas : elles font marcher le PC. Les jeux Steam et Epic se retirent dans leur lanceur.`),
      ...v.applications.map((a) => ligne({ cle: cleAppli(a), gauche: a.icone ? el("img.reglage-image", { src: a.icone, alt: "" }) : icone("paquet"), titre: a.nom,
        texte: enCours.get(cleAppli(a)) || [taille(a), a.description].filter(Boolean).join(" · "), droite: enCours.has(cleAppli(a)) ? el("i.petite-roue") : icone("croix"), aide: "Supprimer", faire: () => supprimer(a) })),
    ];
  }

  // -------------------------------------------------------------- le tout
  const LIRE = { internet: lireInternet, bluetooth: lireBluetooth, son: lireSon, ecran: lireEcran, applications: lireApplications };
  const PAGES = { internet: pageInternet, bluetooth: pageBluetooth, son: pageSon, ecran: pageEcran, applications: pageApplications };

  return {
    SECTIONS,
    fenetre,
    /** Les lignes de la section, ou null si elle n'est pas à nous. */
    contenu(section) {
      if (!PAGES[section]) return null;
      // Relu en entrant, puis de temps en temps : un câble se branche ailleurs.
      if (!enLecture.has(section) && (!lu[section] || Date.now() - lu[section] > 20000)) setTimeout(() => relire(section), 0);
      return PAGES[section]().filter(Boolean);
    },
    /** En entrant dans une section : ce qu'on avait lu a pu changer. */
    entrer(section) { if (PAGES[section]) lu[section] = 0; },
  };
};
