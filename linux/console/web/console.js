// grenOS Console — l'interface de jeu, façon console.
//
// Tout se fait à la manette (et au clavier, et à la souris) :
//   croix / stick  se déplacer          A  choisir, jouer
//   B  retour                           X  détails du jeu
//   Y  rechercher (clavier virtuel)     LB / RB  onglet précédent / suivant
//   Menu (☰) ou Xbox  menu rapide
//
// Le catalogue et les gestes sont ceux de GrenLaunch (jeux.json, lance.rs) :
// voir pont.js. Rien ici ne lance quoi que ce soit lui-même.
"use strict";
(function () {
  const { el, icone, picto, art, couleursDe, jaquette } = window.dessin;
  const { pont, entree, focus2, clavier, reveil } = window;

  const ONGLETS = [
    ["accueil", "Accueil", "maison"],
    ["bibliotheque", "Bibliothèque", "grille"],
    ["boutique", "Boutique", "sac"],
    ["reglages", "Réglages", "reglages"],
  ];
  const ORIGINES = { steam: "Steam", "heroic-legendary": "Epic · Heroic", "heroic-gog": "GOG · Heroic", epic: "Epic", flatpak: "Flathub", "steam-compte": "Steam · à installer" };
  const ETATS = {
    natif: ["ok", "Natif Linux"],
    proton: ["", "Via Proton"],
    nuage: ["alerte", "En nuage"],
    indisponible: ["danger", "Pas sur Linux"],
  };

  const D = {};
  let vue = null;
  let onglet = "accueil";
  let filtreBiblio = "tous";
  let filtreBoutique = "gratuits";
  const enCours = new Map(); // identifiant (flatpak ou apt) → { part, texte }
  const infos = new WeakMap(); // tuile → ce que le grand bandeau en montre
  const couches = []; // fenêtres ouvertes par-dessus la page : { noeud, retour, surFermer }

  // Les derniers jeux lancés, pour l'accueil : « origine|id », le plus récent d'abord.
  const derniers = JSON.parse(localStorage.getItem("console.derniers") || "[]");
  function retenir(origine, id) {
    const c = `${origine}|${id}`;
    const i = derniers.indexOf(c);
    if (i >= 0) derniers.splice(i, 1);
    derniers.unshift(c);
    derniers.length = Math.min(derniers.length, 30);
    localStorage.setItem("console.derniers", JSON.stringify(derniers));
  }

  // ------------------------------------------------------------- le cadre
  function cadre() {
    D.fond = el("div.fond", el("div.fond-image"), el("div.fond-voile"));
    D.onglets = el("nav.onglets", { role: "tablist" },
      el("span.onglet-picto", picto("lb")),
      ...ONGLETS.map(([cle, titre, ic]) => el("button.onglet", {
        type: "button", role: "tab", "data-f": "", "data-cle": `onglet-${cle}`, "data-onglet": cle,
        onclick: () => allerA(cle),
      }, icone(ic), el("span", titre))),
      el("span.onglet-picto", picto("rb")));
    D.manette = el("div.etat-manette");
    D.heure = el("div.heure");
    D.page = el("main.page", { id: "page" });
    D.aide = el("footer.aide");
    D.toasts = el("div.toasts", { "aria-live": "polite" });
    document.body.append(D.fond,
      el("header.barre",
        el("div.marque", icone("manette"), el("b", "grenOS"), el("span", "Console")),
        D.onglets,
        el("div.etats", pont.SIMULE ? el("span.pastille-maquette", { title: "Les lancements et installations sont simulés" }, "Maquette") : null, D.manette, D.heure)),
      D.page, D.aide, D.toasts);
    horloge();
    setInterval(horloge, 15000);
    etatManette();
  }

  function horloge() {
    D.heure.textContent = new Date().toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
  }

  function etatManette() {
    const m = entree.manettes;
    if (m.length) {
      const d = reveil.decrire(m[0]);
      D.manette.replaceChildren(icone("manette"), el("span", m.length > 1 ? `${m.length} manettes` : d.nom.replace(/\s*\(.*\)$/, "")));
      D.manette.classList.add("connectee");
    } else {
      D.manette.replaceChildren(icone("manette"), el("span", "Appuie sur une touche de la manette"));
      D.manette.classList.remove("connectee");
    }
  }
  entree.surConnexion((g, branchee) => {
    setTimeout(etatManette, 50);
    toast(branchee ? `${reveil.decrire(g).nom} : prête.` : "Manette débranchée.");
    if (onglet === "reglages" && !couches.length) dessiner();
  });
  entree.surSource(() => majAide());

  // -------------------------------------------------------------- l'aide
  // La ligne du bas dit ce que fait chaque bouton, là où on est.
  function majAide() {
    const n = focus2.actuel;
    const lignes = [];
    if (clavier.ouvert) { D.aide.hidden = true; return; }
    D.aide.hidden = false;
    const a = (n && n.dataset.aide) || "Choisir";
    lignes.push(["a", a]);
    if (couches.length || onglet !== "accueil") lignes.push(["b", "Retour"]);
    if (n && n.dataset.fiche) lignes.push(["x", "Détails"]);
    if (!couches.length) lignes.push(["y", "Rechercher"], ["lb", ""], ["rb", "Onglets"]);
    lignes.push(["menu", "Menu"]);
    D.aide.replaceChildren(...lignes.map(([b, t]) => el("span.aide-geste", picto(b), t ? el("span", t) : null)));
  }

  function heros(n) {
    const i = infos.get(n);
    const image = D.fond.querySelector(".fond-image");
    if (!i) return;
    image.style.setProperty("--c1", i.couleurs[0]);
    image.style.setProperty("--c2", i.couleurs[1]);
    const fond = i.fond ? `url("${i.fond}")` : "none";
    if (image.dataset.fond !== fond) {
      image.dataset.fond = fond;
      image.classList.remove("visible");
      if (i.fond) {
        const img = new Image();
        img.onload = () => { if (image.dataset.fond === fond) { image.style.backgroundImage = fond; image.classList.add("visible"); } };
        img.src = i.fond;
      } else image.style.backgroundImage = "none";
    }
    if (D.heros && D.page.contains(D.heros)) {
      D.heros.replaceChildren(
        el("span.etiquette", i.etiquette || ""),
        el("h1", i.nom),
        el("p", i.sous || ""));
    }
  }

  focus2.surChangement((n) => { heros(n); majAide(); });

  // ---------------------------------------------------- jeux et actions
  function catalogueDe(b) {
    return vue.jeux.find((j) => (j.steam && String(j.steam) === b.id)
      || (j.identifiant && j.identifiant === b.id)
      || (b.origine === "epic" && j.identifiant && b.id.endsWith(`:${j.identifiant}`)));
  }

  function artBiblio(b) {
    const cat = catalogueDe(b);
    const a = {};
    if (b.origine === "steam" || b.origine === "steam-compte") a.couverture = b.image || art.portrait(b.id);
    else if (cat && cat.steam) a.couverture = art.portrait(cat.steam);
    if (b.origine === "flatpak") a.logo = (cat && cat.logo) || art.icone(b.id);
    else if (cat && cat.logo) a.logo = cat.logo;
    return a;
  }

  function appidDe(b) {
    if (b.origine === "steam" || b.origine === "steam-compte") return b.id;
    const cat = catalogueDe(b);
    return cat && cat.steam ? String(cat.steam) : null;
  }

  async function jouer(origine, id, nom) {
    try {
      const r = await pont.appeler("lance_jouer", { origine, id });
      retenir(origine, id);
      lancement(nom, r && r.geste, origine === "steam" ? id : null);
    } catch (e) { toast(String(e.message || e)); }
  }

  /** L'écran « Lancement de … » ; dans la maquette, il dit le vrai geste. */
  function lancement(nom, geste, appid) {
    const n = el("div.couche.lancement", { style: appid ? `--art:url("${art.heros(appid)}")` : "" },
      el("div.lancement-centre",
        el("div.roue"),
        el("h2", `Lancement de ${nom}…`),
        pont.SIMULE && geste ? el("p.geste", el("span", "Simulé — grenOS ferait : "), el("code", geste)) : null));
    ouvrirCouche(n, { focus: false });
    entree.vibrer(120, 0.5);
    setTimeout(() => fermerCouche(n), pont.SIMULE ? 3200 : 2500);
  }

  async function installerFlatpak(identifiant, nom) {
    enCours.set(identifiant, { part: 0, texte: "Préparation…" });
    redessinerEnPlace();
    try {
      const r = await pont.appeler("lance_installer", { identifiant });
      toast(`Installation de ${nom} depuis Flathub…`, r && r.geste);
    } catch (e) { enCours.delete(identifiant); toast(String(e.message || e)); redessinerEnPlace(); }
  }

  async function installerApt(nom, identifiant) {
    const cle = `${identifiant}-${Date.now()}`;
    enCours.set(identifiant, { part: 2, texte: "Préparation…", cle });
    redessinerEnPlace();
    try {
      const r = await pont.appeler("installer", { cle, nom, source: "apt", identifiant, miseAJour: false });
      toast(`Installation de ${nom}…`, r && r.geste);
    } catch (e) { enCours.delete(identifiant); toast(String(e.message || e)); redessinerEnPlace(); }
  }

  async function steamInstaller(appid, nom) {
    try {
      const r = await pont.appeler("lance_steam_installer", { appid: Number(appid) });
      toast(`Steam s'ouvre sur l'installation de ${nom}. Le jeu apparaîtra ici dès qu'il sera prêt.`, r && r.geste);
    } catch (e) { toast(String(e.message || e)); }
  }

  async function ouvrirPlateforme(plateforme, message) {
    try {
      const r = await pont.appeler("lance_ouvrir", { plateforme });
      toast(message, r && r.geste);
    } catch (e) { toast(String(e.message || e)); }
  }

  /** L'action principale d'un jeu du catalogue — la même logique que lance.js. */
  function actionCatalogue(j) {
    const p = (id) => enCours.get(id);
    if (j.etat === "indisponible") return { texte: "Pas sur Linux", icone: "cadenas", inactif: true };
    if (j.source === "nuage") return { texte: "Jouer en nuage", icone: "nuage", faire: () => jouer("nuage", j.adresse, j.nom) };
    if (j.installe) {
      if (j.source === "steam") return { texte: "Jouer", icone: "jouer", faire: () => jouer("steam", String(j.steam), j.nom) };
      if (j.source === "flatpak") return { texte: "Jouer", icone: "jouer", faire: () => jouer("flatpak", j.identifiant, j.nom) };
      if (j.source === "epic") return { texte: "Jouer", icone: "jouer", faire: () => jouer("epic", j.identifiant, j.nom) };
      if (j.source === "heroic") {
        const parSteam = vue.bibliotheque.find((b) => b.origine === "steam" && b.id === String(j.steam));
        const parEpic = vue.bibliotheque.find((b) => b.origine === "epic" && b.id.endsWith(`:${j.identifiant}`));
        return { texte: "Jouer", icone: "jouer", faire: () => parSteam ? jouer("steam", parSteam.id, j.nom) : parEpic ? jouer("epic", parEpic.id, j.nom) : jouer("heroic-legendary", j.identifiant, j.nom) };
      }
    }
    if (j.source === "flatpak") return { texte: "Installer", icone: "paquet", progres: p(j.identifiant), faire: () => installerFlatpak(j.identifiant, j.nom) };
    if (j.source === "steam") {
      if (!vue.steam) return { texte: "Installer Steam d'abord", icone: "paquet", progres: p("com.valvesoftware.Steam"), faire: () => installerFlatpak("com.valvesoftware.Steam", "Steam") };
      return { texte: "Installer avec Steam", icone: "paquet", faire: () => steamInstaller(j.steam, j.nom) };
    }
    if (j.source === "epic") {
      if (!vue.epic) return { texte: "Installer le lanceur Epic d'abord", icone: "paquet", progres: p("epic-games-launcher"), faire: () => installerApt("Lanceur Epic Games", "epic-games-launcher") };
      return { texte: "Obtenir dans le lanceur Epic", icone: "paquet", faire: () => ouvrirPlateforme("epic", `Le lanceur Epic s'ouvre : installe ${j.nom}, il apparaîtra ici.`) };
    }
    if (j.source === "heroic") {
      if (!vue.heroic) return { texte: "Installer Heroic d'abord", icone: "paquet", progres: p("com.heroicgameslauncher.hgl"), faire: () => installerFlatpak("com.heroicgameslauncher.hgl", "Heroic") };
      return { texte: "Obtenir dans Heroic", icone: "paquet", faire: () => ouvrirPlateforme("heroic", `Heroic s'ouvre : connecte ton compte Epic, puis installe ${j.nom}. Il apparaîtra ici.`) };
    }
    return { texte: "Indisponible", icone: "cadenas", inactif: true };
  }

  function actionPlateforme(p) {
    if (p.installe) {
      if (["steam", "heroic", "epic"].includes(p.cle)) return { texte: "Ouvrir", icone: "jouer", faire: () => ouvrirPlateforme(p.cle, `${p.nom} s'ouvre.`) };
      return { texte: "Ouvrir", icone: "jouer", faire: () => jouer("flatpak", p.identifiant, p.nom) };
    }
    if (p.source === "apt") return { texte: "Installer", icone: "paquet", progres: enCours.get(p.identifiant), faire: () => installerApt(p.nom, p.identifiant) };
    return { texte: "Installer", icone: "paquet", progres: enCours.get(p.identifiant), faire: () => installerFlatpak(p.identifiant, p.nom) };
  }

  // --------------------------------------------------------------- tuiles
  function tuile({ cle, nom, sous, couleurs, art: a, forme = "portrait", aide, fiche, faire, etiquette, fond, progres, badge }) {
    const t = el(`button.tuile.${forme}`, {
      type: "button", "data-f": "", "data-cle": cle, "data-aide": aide || "Choisir",
      "data-fiche": fiche ? "1" : null, onclick: faire,
      "aria-label": nom,
    },
    jaquette(nom, couleurs, a),
    badge ? el("span.tuile-badge", badge) : null,
    progres ? el("div.tuile-progres", el("i", { style: `width:${Math.max(3, progres.part)}%` })) : null,
    el("div.tuile-legende", el("b", nom), sous ? el("small", sous) : null));
    if (fiche) t._fiche = fiche;
    infos.set(t, { nom, sous, couleurs, etiquette, fond });
    return t;
  }

  function tuileBiblio(b, forme = "portrait") {
    const cat = catalogueDe(b);
    const couleurs = cat ? cat.couleurs : couleursDe(b.nom);
    const appid = appidDe(b);
    const sous = ORIGINES[b.origine] + (b.taille_go > 0.05 ? ` · ${b.taille_go.toFixed(1).replace(".", ",")} Go` : "");
    if (b.origine === "steam-compte") {
      return tuile({ cle: `compte-${b.id}`, nom: b.nom, sous, couleurs, art: artBiblio(b), forme, aide: "Installer",
        etiquette: "Dans ton compte Steam", fond: art.heros(b.id), badge: "À installer",
        fiche: () => ficheBiblio(b), faire: () => ficheBiblio(b) });
    }
    return tuile({ cle: `biblio-${b.origine}-${b.id}`, nom: b.nom, sous, couleurs, art: artBiblio(b), forme, aide: "Jouer",
      etiquette: "Prêt à jouer", fond: appid ? art.heros(appid) : null,
      fiche: () => ficheBiblio(b), faire: () => jouer(b.origine, b.id, b.nom) });
  }

  function tuileCatalogue(j, forme = "paysage") {
    const [, etat] = ETATS[j.etat];
    const a = { couverture: j.steam ? (forme === "portrait" ? art.portrait(j.steam) : art.bandeau(j.steam)) : null,
      logo: j.logo || (j.source === "flatpak" ? art.icone(j.identifiant) : null) };
    const act = actionCatalogue(j);
    return tuile({ cle: `jeu-${j.cle}`, nom: j.nom, sous: `${j.genre} · ${etat}`, couleurs: j.couleurs, art: a, forme,
      aide: "Voir", etiquette: j.installe ? "Installé" : etat, fond: j.steam ? art.heros(j.steam) : null,
      progres: act.progres, badge: j.installe ? "Installé" : null,
      fiche: () => ficheCatalogue(j), faire: () => ficheCatalogue(j) });
  }

  function tuilePlateforme(p) {
    const act = actionPlateforme(p);
    return tuile({ cle: `plateforme-${p.cle}`, nom: p.nom, sous: p.installe ? "Installée" : "À installer", couleurs: p.couleurs,
      art: { logo: p.source === "apt" ? null : art.icone(p.identifiant) }, forme: "carre", aide: act.texte,
      etiquette: "Plateforme", progres: act.progres, badge: p.installe ? "Installée" : null,
      fiche: () => fichePlateforme(p), faire: () => fichePlateforme(p) });
  }

  function rangee(titre, tuiles, cle) {
    if (!tuiles.length) return null;
    return el("section.rangee", el("h2", titre), el("div.rangee-tuiles", { "data-groupe": cle }, ...tuiles));
  }

  // ------------------------------------------------------------- les pages
  function bibliothequeTriee() {
    const rang = (b) => { const i = derniers.indexOf(`${b.origine}|${b.id}`); return i < 0 ? 999 : i; };
    return vue.bibliotheque.slice().sort((a, b) => rang(a) - rang(b) || a.nom.localeCompare(b.nom, "fr"));
  }

  function pageAccueil() {
    D.heros = el("div.heros");
    const gratuits = vue.jeux.filter((j) => !j.installe && j.etat !== "indisponible" && /Gratuit|Libre/.test(j.genre));
    const biblio = bibliothequeTriee();
    return [
      D.heros,
      biblio.length
        ? rangee("Mes jeux", biblio.map((b) => tuileBiblio(b)), "mes-jeux")
        : el("section.vide", el("h2", "Ta bibliothèque est vide"), el("p", "Installe un jeu depuis la Boutique : il apparaîtra ici.")),
      rangee("Gratuits à installer", gratuits.slice(0, 18).map((j) => tuileCatalogue(j)), "gratuits"),
      rangee("Dans ton compte Steam", vue.compte.map((b) => tuileBiblio(b, "portrait")), "compte"),
      rangee("Plateformes", vue.plateformes.map(tuilePlateforme), "plateformes"),
    ];
  }

  function puces(liste, actif, changer, groupe) {
    return el("div.puces", { "data-groupe": groupe }, ...liste.map(([cle, texte, n]) =>
      el("button.puce", { type: "button", "data-f": "", "data-cle": `${groupe}-${cle}`, "aria-pressed": String(actif === cle),
        onclick: () => { changer(cle); dessiner(`${groupe}-${cle}`); } }, texte, n != null ? el("small", ` ${n}`) : null)));
  }

  function boutonRecherche() {
    return el("button.puce.chercher", { type: "button", "data-f": "", "data-cle": "chercher", "data-aide": "Rechercher", onclick: recherche },
      icone("loupe"), "Rechercher", picto("y"));
  }

  function pageBibliotheque() {
    const n = (o) => vue.bibliotheque.filter((b) => o.includes(b.origine)).length;
    const FILTRES = [
      ["tous", "Tous", vue.bibliotheque.length],
      ["steam", "Steam", n(["steam"])],
      ["epic", "Epic", n(["epic", "heroic-legendary"])],
      ["gog", "GOG", n(["heroic-gog"])],
      ["flatpak", "Flathub", n(["flatpak"])],
      ["compte", "Compte Steam", vue.compte.length],
    ].filter(([cle, , nb]) => cle === "tous" || nb > 0);
    const garde = { tous: () => true, steam: (b) => b.origine === "steam", epic: (b) => b.origine === "epic" || b.origine === "heroic-legendary",
      gog: (b) => b.origine === "heroic-gog", flatpak: (b) => b.origine === "flatpak" };
    const liste = filtreBiblio === "compte" ? vue.compte : bibliothequeTriee().filter(garde[filtreBiblio] || garde.tous);
    return [
      el("div.entete-page", el("h1", "Bibliothèque"), el("div.outils", puces(FILTRES, filtreBiblio, (c) => { filtreBiblio = c; }, "filtres-biblio"), boutonRecherche())),
      liste.length ? el("div.grille", { "data-groupe": "grille-biblio" }, ...liste.map((b) => tuileBiblio(b)))
        : el("section.vide", el("h2", "Rien ici"), el("p", "Aucun jeu de cette origine.")),
    ];
  }

  function pageBoutique() {
    const FILTRES = [["gratuits", "Gratuits"], ["natif", "Natifs Linux"], ["proton", "Via Proton"], ["nuage", "En nuage"], ["tout", "Tout"]];
    const garde = {
      gratuits: (j) => /Gratuit|Libre/.test(j.genre) && j.etat !== "indisponible",
      natif: (j) => j.etat === "natif", proton: (j) => j.etat === "proton", nuage: (j) => j.etat === "nuage",
      tout: () => true,
    };
    const jeux = vue.jeux.filter(garde[filtreBoutique]);
    return [
      el("div.entete-page", el("h1", "Boutique"), el("div.outils", puces(FILTRES, filtreBoutique, (c) => { filtreBoutique = c; }, "filtres-boutique"), boutonRecherche())),
      el("p.chapeau", "Le catalogue de GrenLaunch : chaque jeu s'installe par le bon chemin — Flathub, Steam, Heroic ou le lanceur Epic."),
      el("div.grille.paysage", { "data-groupe": "grille-boutique" }, ...jeux.map((j) => tuileCatalogue(j))),
    ];
  }

  function ligneReglage({ cle, titre, texte, droite, faire, aide }) {
    return el("button.reglage", { type: "button", "data-f": "", "data-cle": cle, "data-aide": aide || "Choisir", onclick: faire },
      el("div.reglage-texte", el("b", titre), texte ? el("small", texte) : null), droite || null);
  }

  function interrupteur(actif) { return el("span.interrupteur", { "aria-checked": String(actif), role: "switch" }, el("i")); }

  // Les mises à jour de la Console : un paquet à elle (grenos-console),
  // publié seul sur GitHub (version « console-v… », console.yml). Celles de
  // grenOS ne la touchent pas, et elle ne touche pas grenOS. On ne demande à
  // GitHub que quand la personne le demande.
  const maj = { etat: "inconnu", version: null, disponible: null, part: 0 };

  function ligneMaj() {
    const v = maj.version ? `Version ${maj.version}` : "Version installée";
    const textes = {
      inconnu: [`${v}. Ses mises à jour arrivent à part de celles de grenOS, depuis GitHub.`, "Chercher", "Chercher une mise à jour"],
      cherche: ["Je demande à GitHub…", "Patiente", "Chercher une mise à jour"],
      ajour: [`${v} : c'est la dernière.`, "Chercher", "grenOS Console est à jour"],
      dispo: [`${v} installée. La version ${maj.disponible} est prête sur GitHub : seule la Console change.`, "Mettre à jour", `Mettre à jour vers ${maj.disponible}`],
      encours: [`Téléchargement de la version ${maj.disponible} depuis GitHub… ${maj.part} %`, "Patiente", "Mise à jour de grenOS Console"],
    };
    const [texte, aide, titre] = textes[maj.etat];
    return ligneReglage({
      cle: "maj", titre, texte, aide,
      droite: maj.etat === "encours" ? el("div.progression.petite", el("i", { style: `width:${Math.max(3, maj.part)}%` })) : icone("github"),
      faire: () => (maj.etat === "dispo" ? mettreAJour() : maj.etat === "inconnu" || maj.etat === "ajour" ? chercherMaj() : null),
    });
  }

  async function chercherMaj() {
    maj.etat = "cherche"; dessiner("maj");
    try {
      const e = await pont.appeler("console_etat", { enLigne: true });
      maj.version = e.version;
      maj.disponible = e.disponible;
      maj.etat = e.disponible && e.disponible !== e.version ? "dispo" : "ajour";
    } catch (e) { maj.etat = "inconnu"; toast(String(e.message || e)); }
    dessiner("maj");
  }

  async function mettreAJour() {
    const cle = `grenos-console-${Date.now()}`;
    maj.etat = "encours"; maj.part = 0;
    enCours.set("grenos-console", { part: 0, texte: "", cle, maj: true });
    dessiner("maj");
    try {
      const r = await pont.appeler("console_installer", { cle });
      toast(`Mise à jour de grenOS Console vers ${maj.disponible}…`, r && r.geste);
    } catch (e) { enCours.delete("grenos-console"); maj.etat = "dispo"; toast(String(e.message || e)); dessiner("maj"); }
  }

  function pageReglages() {
    const m = entree.manettes.map((g) => reveil.decrire(g));
    const premiere = m.find((d) => d.possible) || m[0];
    const actif = reveil.actif;
    return [
      el("div.entete-page", el("h1", "Réglages")),
      el("section.groupe-reglages",
        el("h2", "Manette"),
        ligneReglage({
          cle: "reveil", titre: "Réveil par la manette",
          texte: actif
            ? "Activé : en veille, une touche de la manette réveille le PC. Il s'allume toujours au bouton du boîtier."
            : "Quand le PC est en veille, une touche de la manette le réveille. Il s'allume toujours au bouton du boîtier.",
          droite: interrupteur(actif), aide: actif ? "Désactiver" : "Activer",
          faire: async () => {
            if (!actif && premiere && !premiere.possible) toast("Cette manette est en Bluetooth : branche-la en USB, ou passe par l'adaptateur Xbox, pour qu'elle réveille le PC.");
            const r = await reveil.changer(!actif, premiere && premiere.usb);
            toast(actif ? "Réveil par la manette désactivé." : "Réveil par la manette activé.", r && r.geste);
            dessiner("reveil");
          },
        }),
        ligneReglage({ cle: "reveil-comment", titre: "Comment ça marche", texte: "Ce que grenOS règle, et ce qui dépend du BIOS.", droite: icone("info"), aide: "Lire", faire: () => ficheReveil(premiere) }),
        ligneReglage({ cle: "vibrer", titre: "Tester la vibration", texte: m.length ? m.map((d) => d.nom + (d.usb ? ` (${d.cle})` : "")).join(" · ") : "Aucune manette vue : appuie sur une touche de la manette.", droite: icone("manette"), aide: "Vibrer", faire: () => { entree.vibrer(300, 0.8); toast(m.length ? "Bzzz." : "Aucune manette vue."); } })),
      el("section.groupe-reglages",
        el("h2", "grenOS Console"),
        ligneMaj(),
        ligneReglage({ cle: "bureau", titre: "Retour au bureau", texte: "Quitter la Console et retrouver grenOS.", droite: icone("bureau"), aide: "Quitter", faire: quitter }),
        ligneReglage({ cle: "desinstaller", titre: "Désinstaller le mode jeu", texte: "Tout part, le PC redevient comme avant. Aussi dans Paramètres de grenOS.", droite: icone("paquet"), aide: "Voir", faire: ficheDesinstaller })),
    ];
  }

  function dessiner(cleFocus) {
    if (!vue) return;
    D.onglets.querySelectorAll(".onglet").forEach((o) => o.setAttribute("aria-selected", String(o.dataset.onglet === onglet)));
    const cle = cleFocus || (focus2.actuel && D.page.contains(focus2.actuel) ? focus2.actuel.dataset.cle : null);
    const contenu = { accueil: pageAccueil, bibliotheque: pageBibliotheque, boutique: pageBoutique, reglages: pageReglages }[onglet]();
    D.page.dataset.onglet = onglet;
    D.page.replaceChildren(...contenu.filter(Boolean));
    if (!couches.length) {
      const n = cle && D.page.querySelector(`[data-cle="${CSS.escape(cle)}"]`);
      if (n) focus2.poser(n, { defiler: false });
      else focus2.premier(D.page);
    }
    majAide();
  }

  /** Après une installation : redessiner la page ET la fiche ouverte. */
  function redessinerEnPlace() {
    const haut = couches[couches.length - 1];
    if (haut && haut.redessiner) haut.redessiner();
    else dessiner();
  }

  function allerA(cle) {
    if (onglet === cle && !couches.length) return;
    while (couches.length) fermerCouche(couches[couches.length - 1].noeud);
    onglet = cle;
    D.page.scrollTop = 0;
    dessiner(null);
    focus2.premier(D.page);
  }

  // ------------------------------------------------------------- couches
  function ouvrirCouche(noeud, { focus = true, surFermer, redessiner } = {}) {
    const c = { noeud, retour: focus2.actuel, surFermer, redessiner };
    couches.push(c);
    document.body.append(noeud);
    if (focus) focus2.premier(noeud);
    majAide();
    return c;
  }

  function fermerCouche(noeud) {
    const i = couches.findIndex((c) => c.noeud === noeud);
    if (i < 0) return;
    const [c] = couches.splice(i, 1);
    noeud.classList.add("sortie");
    noeud.hidden = true;
    setTimeout(() => noeud.remove(), 200);
    if (c.surFermer) c.surFermer();
    if (i === couches.length) {
      if (c.retour && document.body.contains(c.retour)) focus2.poser(c.retour, { defiler: false });
      else focus2.premier(couches.length ? couches[couches.length - 1].noeud : D.page);
    }
    majAide();
  }

  // -------------------------------------------------------------- fiches
  function boutonAction(act, cle = "action") {
    if (act.progres) {
      return el("div.action-progres", { "data-f": "", "data-cle": cle, tabindex: "0", "data-aide": "Patiente" },
        el("div.progression", el("i", { style: `width:${Math.max(3, act.progres.part)}%` })), el("small", act.progres.texte));
    }
    return el("button.bouton.principal", { type: "button", "data-f": "", "data-cle": cle, disabled: act.inactif || null,
      "data-aide": act.texte, onclick: () => act.faire && act.faire() }, icone(act.icone), act.texte);
  }

  function fiche({ nom, couleurs, image, appid, etiquettes, texte, actions, details }) {
    const n = el("div.couche.fiche", { role: "dialog", "aria-label": nom, style: appid ? `--art:url("${art.heros(appid)}")` : "" },
      el("div.fiche-fond", { style: `--c1:${couleurs[0]};--c2:${couleurs[1]}` }),
      el("div.fiche-corps",
        el("div.fiche-jaquette", image),
        el("div.fiche-texte",
          el("div.badges", ...etiquettes.filter(Boolean).map(([genre, t]) => el(`span.badge${genre ? "." + genre : ""}`, t))),
          el("h1", nom),
          texte ? el("p.fiche-note", texte) : null,
          details || null,
          el("div.fiche-actions", ...actions,
            el("button.bouton", { type: "button", "data-f": "", "data-cle": "retour", "data-aide": "Retour", onclick: () => fermerCouche(n) }, picto("b"), "Retour")))));
    return n;
  }

  /** Ouvre une fiche et la redessine à chaque progrès d'installation. */
  function ouvrirFiche(construire) {
    let noeud = construire();
    const c = ouvrirCouche(noeud);
    c.redessiner = () => {
      const cle = focus2.actuel && noeud.contains(focus2.actuel) ? focus2.actuel.dataset.cle : "action";
      const nouveau = construire();
      nouveau.classList.add("sans-entree");
      noeud.replaceWith(nouveau);
      noeud = nouveau;
      c.noeud = nouveau;
      const n = nouveau.querySelector(`[data-cle="${cle}"]`) || nouveau.querySelector("[data-f]");
      if (n) focus2.poser(n, { defiler: false });
      dessinerDessous();
    };
  }

  // La page sous la fiche suit aussi (une tuile passe à « Installé »).
  // Le focus reste dans la fiche ; le retour (B) retrouve la tuile par sa clé.
  function dessinerDessous() {
    const c = couches[0];
    const cle = c && c.retour && c.retour.dataset.cle;
    D.page.replaceChildren(...{ accueil: pageAccueil, bibliotheque: pageBibliotheque, boutique: pageBoutique, reglages: pageReglages }[onglet]().filter(Boolean));
    if (c && cle) c.retour = D.page.querySelector(`[data-cle="${CSS.escape(cle)}"]`) || null;
  }

  function ficheCatalogue(j0) {
    ouvrirFiche(() => {
      const j = vue.jeux.find((x) => x.cle === j0.cle) || j0;
      const [genre, etat] = ETATS[j.etat];
      const act = actionCatalogue(j);
      const a = { couverture: j.steam ? art.portrait(j.steam) : null, logo: j.logo || (j.source === "flatpak" ? art.icone(j.identifiant) : null) };
      return fiche({
        nom: j.nom, couleurs: j.couleurs, appid: j.steam, image: jaquette(j.nom, j.couleurs, a),
        etiquettes: [[genre, etat], ["", j.genre], j.installe ? ["ok", "Installé"] : null],
        texte: j.note, actions: [boutonAction(act)],
      });
    });
  }

  function ficheBiblio(b0) {
    ouvrirFiche(() => {
      const b = vue.bibliotheque.find((x) => x.id === b0.id && x.origine === b0.origine) || vue.compte.find((x) => x.id === b0.id) || b0;
      const cat = catalogueDe(b);
      const couleurs = cat ? cat.couleurs : couleursDe(b.nom);
      const enCompte = b.origine === "steam-compte";
      const installeMaintenant = enCompte && vue.bibliotheque.find((x) => x.origine === "steam" && x.id === b.id);
      const act = installeMaintenant
        ? { texte: "Jouer", icone: "jouer", faire: () => jouer("steam", b.id, b.nom) }
        : enCompte
          ? { texte: "Installer avec Steam", icone: "paquet", faire: () => steamInstaller(b.id, b.nom) }
          : { texte: "Jouer", icone: "jouer", faire: () => jouer(b.origine, b.id, b.nom) };
      const etiquettes = [["", ORIGINES[installeMaintenant ? "steam" : b.origine]]];
      if (cat) etiquettes.push([ETATS[cat.etat][0], ETATS[cat.etat][1]], ["", cat.genre]);
      if (b.taille_go > 0.05) etiquettes.push(["", `${b.taille_go.toFixed(1).replace(".", ",")} Go`]);
      return fiche({
        nom: b.nom, couleurs, appid: appidDe(b), image: jaquette(b.nom, couleurs, artBiblio(b)),
        etiquettes, texte: cat ? cat.note : null, actions: [boutonAction(act)],
        details: pont.SIMULE ? el("p.geste", el("span", "Geste de lancement : "), el("code", (() => { try { return pont.gesteJouer(enCompte ? "steam" : b.origine, b.id); } catch (e) { return String(e.message); } })())) : null,
      });
    });
  }

  function fichePlateforme(p0) {
    ouvrirFiche(() => {
      const p = vue.plateformes.find((x) => x.cle === p0.cle) || p0;
      return fiche({
        nom: p.nom, couleurs: p.couleurs, image: jaquette(p.nom, p.couleurs, { logo: p.source === "apt" ? null : art.icone(p.identifiant) }),
        etiquettes: [["", "Plateforme"], p.installe ? ["ok", "Installée"] : null, ["", p.source === "apt" ? "Paquet Debian" : "Flathub"]],
        texte: p.note, actions: [boutonAction(actionPlateforme(p))],
      });
    });
  }

  function ficheReveil(d) {
    const usb = d && d.possible ? d.usb : { vendeur: "045e", produit: "0b12" };
    ouvrirFiche(() => fiche({
      nom: "Réveil par la manette", couleurs: ["#0b1220", "#7c3aed"], image: el("div.fiche-icone", icone("lune")),
      etiquettes: [["", "Manette"], reveil.actif ? ["ok", "Activé"] : ["", "Désactivé"], pont.SIMULE ? ["alerte", "Maquette : rien n'est écrit"] : null],
      texte: "Le PC s'allume toujours au bouton du boîtier. En veille, une touche de la manette le réveille : le port USB de la manette (ou de l'adaptateur Xbox) a le droit de réveiller le PC. Ce droit arrive avec le mode jeu et repart avec lui : désactivé ou désinstallé, les ports reprennent leur réglage d'avant.",
      details: el("div.details-reveil",
        el("p", d ? `Manette vue : ${d.nom}${d.usb ? ` (${d.cle})` : ""}.` : "Aucune manette vue pour l'instant : l'exemple ci-dessous est celui d'une manette Xbox Series en USB."),
        el("p", "La ligne de la règle, livrée avec le mode jeu, qui prend cette manette :"),
        el("pre", reveil.regle(usb)),
        el("p.note", "Dans le BIOS : laisse l'USB alimenté en veille (désactive « ErP », active « Power on by USB » selon ta carte mère). En Bluetooth, la manette ne peut pas réveiller le PC.")),
      actions: [],
    }));
  }

  function ficheDesinstaller() {
    let n = null;
    ouvrirFiche(() => (n = fiche({
      nom: "Désinstaller grenOS Console", couleurs: ["#1a0b0b", "#7f1d1d"], image: el("div.fiche-icone.danger", icone("paquet")),
      etiquettes: [["", "Mode jeu"], pont.SIMULE ? ["alerte", "Maquette : rien n'est retiré"] : null],
      texte: "Le PC redevient exactement comme avant l'installation. Tes jeux, Steam, Heroic et le lanceur Epic ne bougent pas.",
      details: el("ul.liste-retrait",
        el("li", "le paquet grenos-console et toute l'interface ;"),
        el("li", "la règle de réveil par la manette : les ports USB reprennent leur réglage d'avant ;"),
        el("li", "le réglage « réveil coupé », s'il existe ;"),
        el("li", "ce que la Console a gardé dans ton dossier personnel (derniers jeux lancés…)."),
        el("li.note", "Rien ne démarrait tout seul : il n'y a ni service ni démarrage automatique à arrêter.")),
      actions: [boutonAction({ texte: "Désinstaller", icone: "eteindre", faire: async () => {
        const r = await pont.appeler("console_desinstaller", {});
        fermerCouche(n);
        toast(pont.SIMULE ? "Simulé : grenOS Console serait désinstallé." : "grenOS Console est désinstallé.", r && r.geste);
      } })],
    })));
  }

  // ------------------------------------------------------------ recherche
  const sansAccents = (s) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

  function recherche() {
    let texte = "";
    const champ = el("button.champ-recherche", { type: "button", "data-f": "", "data-cle": "champ", "data-aide": "Écrire", onclick: () => saisir() });
    const resultats = el("div.resultats");
    const n = el("div.couche.recherche", { role: "dialog", "aria-label": "Rechercher" },
      el("div.recherche-tete", icone("loupe"), champ), resultats);

    function remplir() {
      const q = sansAccents(texte.trim());
      champ.replaceChildren(texte ? el("span", texte) : el("span.indice", "Un jeu, une plateforme…"));
      if (!q) { resultats.replaceChildren(el("p.indice-grand", "Tape le nom d'un jeu.")); return; }
      const ok = (s) => sansAccents(s).includes(q);
      const biblio = vue.bibliotheque.filter((b) => ok(b.nom));
      const compte = vue.compte.filter((b) => ok(b.nom));
      const jeux = vue.jeux.filter((j) => ok(j.nom) && !j.installe);
      const plateformes = vue.plateformes.filter((p) => ok(p.nom));
      const blocs = [
        rangee("Dans ta bibliothèque", biblio.map((b) => tuileBiblio(b)), "r-biblio"),
        rangee("Dans ton compte Steam", compte.map((b) => tuileBiblio(b)), "r-compte"),
        rangee("Boutique", jeux.slice(0, 24).map((j) => tuileCatalogue(j)), "r-jeux"),
        rangee("Plateformes", plateformes.map(tuilePlateforme), "r-plateformes"),
      ].filter(Boolean);
      resultats.replaceChildren(...(blocs.length ? blocs : [el("p.indice-grand", `Rien pour « ${texte.trim()} ».`)]));
    }

    function saisir() {
      clavier.ouvrir({
        titre: "Rechercher un jeu", valeur: texte, indice: "Un jeu, une plateforme…",
        surChange: (v) => { texte = v; remplir(); },
        surValider: () => { const t = resultats.querySelector("[data-f]"); focus2.poser(t || champ); majAide(); },
        surFermer: () => { focus2.poser(champ); majAide(); },
      });
      majAide();
    }

    ouvrirCouche(n, { redessiner: () => remplir() });
    remplir();
    focus2.poser(champ);
    saisir();
  }

  // ----------------------------------------------------------- menu rapide
  function menuRapide() {
    if (couches.some((c) => c.noeud.classList.contains("menu-rapide"))) return;
    const entreeMenu = (cle, ic, texte, faire) => el("button.menu-entree", { type: "button", "data-f": "", "data-cle": cle, onclick: faire }, icone(ic), el("span", texte));
    const n = el("div.couche.menu-rapide", { role: "dialog", "aria-label": "Menu" },
      el("div.menu-panneau",
        el("div.menu-tete", el("b", "grenOS Console"), el("span", D.heure.textContent)),
        entreeMenu("m-accueil", "maison", "Accueil", () => allerA("accueil")),
        entreeMenu("m-chercher", "loupe", "Rechercher", () => { fermerCouche(n); recherche(); }),
        entreeMenu("m-reglages", "reglages", "Réglages", () => allerA("reglages")),
        entreeMenu("m-bureau", "bureau", "Retour au bureau", () => { fermerCouche(n); quitter(); }),
        entreeMenu("m-veille", "lune", "Mettre en veille", async () => {
          fermerCouche(n);
          const r = await pont.appeler("console_veille", {});
          toast(pont.SIMULE ? `Simulé : le PC se mettrait en veille.${reveil.actif ? " Une touche de la manette le réveillerait." : ""}` : "Mise en veille…", r && r.geste);
        }),
        entreeMenu("m-eteindre", "eteindre", "Éteindre", () => { fermerCouche(n); toast(pont.SIMULE ? "Simulé : le PC s'éteindrait." : "Arrêt…"); })));
    n.addEventListener("click", (e) => { if (e.target === n) fermerCouche(n); });
    ouvrirCouche(n);
  }

  async function quitter() {
    const r = await pont.appeler("console_quitter", {});
    toast(pont.SIMULE ? "Simulé : retour au bureau." : "À bientôt.", r && r.geste);
  }

  // --------------------------------------------------------------- toasts
  function toast(texte, geste) {
    const t = el("div.toast", el("span", texte), pont.SIMULE && geste ? el("code", geste) : null);
    D.toasts.append(t);
    while (D.toasts.children.length > 3) D.toasts.firstChild.remove();
    setTimeout(() => { t.classList.add("sortie"); setTimeout(() => t.remove(), 300); }, 5200);
  }

  // --------------------------------------------------------------- gestes
  function geste(nom) {
    const haut = couches[couches.length - 1];
    switch (nom) {
      case "haut": case "bas": case "gauche": case "droite":
        if (!focus2.deplacer(nom)) entree.vibrer(30, 0.15);
        return true;
      case "a":
        if (focus2.actuel) { focus2.actuel.click(); entree.vibrer(25, 0.2); }
        return true;
      case "b":
        if (haut) { if (!haut.noeud.classList.contains("lancement") || pont.SIMULE) fermerCouche(haut.noeud); }
        else if (onglet !== "accueil") allerA("accueil");
        else entree.vibrer(40, 0.2);
        return true;
      case "x":
        if (focus2.actuel && focus2.actuel._fiche) focus2.actuel._fiche();
        return true;
      case "y":
        if (!haut) recherche();
        return true;
      case "lb": case "rb": {
        if (haut) return true;
        const i = ONGLETS.findIndex(([c]) => c === onglet);
        const j = (i + (nom === "rb" ? 1 : -1) + ONGLETS.length) % ONGLETS.length;
        allerA(ONGLETS[j][0]);
        return true;
      }
      case "menu":
        if (haut && haut.noeud.classList.contains("menu-rapide")) fermerCouche(haut.noeud);
        else menuRapide();
        return true;
      case "guide":
        allerA("accueil");
        return true;
      default:
        return false;
    }
  }
  entree.ecouter(geste);

  // ------------------------------------------------------- rafraîchir
  async function rafraichir() {
    const avant = vue ? new Set(vue.bibliotheque.map((b) => `${b.origine}|${b.id}`)) : null;
    vue = await pont.appeler("lance_vue", { images: false });
    if (avant) {
      const arrives = vue.bibliotheque.filter((b) => !avant.has(`${b.origine}|${b.id}`));
      if (arrives.length) toast(`${arrives.map((b) => b.nom).join(", ")} : prêt à jouer.`);
    }
    if (clavier.ouvert) return;
    redessinerEnPlace();
  }

  pont.ecouter("lance-progres", (p) => { enCours.set(p.identifiant, p); redessinerEnPlace(); });
  pont.ecouter("lance-fin", (f) => { enCours.delete(f.identifiant); toast(f.texte); rafraichir(); });
  pont.ecouter("installation", (a) => {
    const id = [...enCours.keys()].find((k) => enCours.get(k).cle === a.cle);
    if (!id) return;
    if (enCours.get(id).maj) {
      if (a.fin) {
        enCours.delete(id);
        if (a.bien) { maj.version = maj.disponible; maj.etat = "ajour"; toast(`grenOS Console est à jour (${maj.version}). grenOS n'a pas changé.`); }
        else { maj.etat = "dispo"; toast("La mise à jour a échoué. Vérifie la connexion."); }
      } else if (a.part != null) maj.part = a.part;
      if (onglet === "reglages" && !couches.length) dessiner("maj");
      return;
    }
    if (a.fin) { enCours.delete(id); toast(a.bien ? "Installé." : "L'installation a échoué."); rafraichir(); return; }
    enCours.set(id, { ...enCours.get(id), part: a.part ?? enCours.get(id).part, texte: a.texte || enCours.get(id).texte });
    redessinerEnPlace();
  });
  pont.ecouter("bibliotheque-changee", () => rafraichir());

  (async function () {
    cadre();
    vue = await pont.appeler("lance_vue", { images: false });
    pont.appeler("console_etat", { enLigne: false }).then((e) => { maj.version = e.version; }).catch(() => {});
    dessiner();
    focus2.premier(D.page);
    // Dans grenOS, comme GrenLaunch : relire la bibliothèque toutes les dix
    // secondes, pour voir arriver ce que Steam ou Heroic installent.
    if (!pont.SIMULE) setInterval(() => { if (!document.hidden && !clavier.ouvert) rafraichir(); }, 10000);
  })();
})();
