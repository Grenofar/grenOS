// grenOS Console — l'interface de jeu, façon console.
//
// Tout se fait à la manette (et au clavier, et à la souris) :
//   croix / stick  se déplacer          A  choisir, jouer
//   B  retour                           X  détails du jeu
//   Y  rechercher (clavier virtuel)     LB / RB  onglet précédent / suivant
//   Vue   amis
//   Xbox  le menu (veille, éteindre…) ; pendant un jeu, le volet par-dessus ;
//         pendant un chargement, l'annuler ; depuis le bureau, revenir ici
//
// Le catalogue et les gestes sont ceux de GrenLaunch (jeux.json, lance.rs) :
// voir pont.js. Rien ici ne lance quoi que ce soit lui-même.
"use strict";
(function () {
  const { el, icone, picto, art, anneau, couleursDe, jaquette } = window.dessin;
  const { pont, entree, focus2, clavier, reveil } = window;

  const ONGLETS = [
    ["accueil", "Accueil", "maison"],
    ["bibliotheque", "Bibliothèque", "grille"],
    ["boutique", "Boutique", "sac"],
    ["reglages", "Réglages", "reglages"],
  ];
  const ORIGINES = { steam: "Steam", "heroic-legendary": "Epic · Heroic", "heroic-gog": "GOG · Heroic", epic: "Epic", flatpak: "Flathub", "steam-compte": "Steam · à installer" };
  const ETATS = {
    natif: ["ok", "Natif Linux", "Fait pour Linux : il tourne tel quel."],
    proton: ["", "Via Proton", "Un jeu Windows que Proton fait tourner sous Linux."],
    nuage: ["alerte", "En nuage", "Il tourne sur un serveur et arrive en vidéo : rien à installer."],
    indisponible: ["danger", "Pas sur Linux", "Son éditeur bloque Linux : aucun réglage n'y change rien."],
  };
  const SOURCES = { flatpak: "S'installe depuis Flathub", steam: "S'installe avec Steam", heroic: "S'obtient dans Heroic (Epic, GOG)", epic: "S'obtient dans le lanceur Epic", nuage: "Se joue en nuage", aucune: "Pas d'installation possible" };

  const D = {};
  let vue = null;
  let onglet = "accueil";
  let rayon = "tout"; // la catégorie de la bibliothèque
  let section = "manette"; // la partie des réglages
  let amis = null; // { comptes, amis, moi }
  let perimee = false; // l'accueil a changé pendant qu'une fenêtre le couvrait
  let ouvert = null; // le jeu ouvert en arrière-plan : { origine, id, nom, appid }
  let demarrage = "grenos";
  let discord = null; // le widget du serveur Discord choisi
  let compteDiscord = { connecte: false, pseudo: null, avatar: null, serveurs: [] };
  let droite = "amis"; // ce que montre la droite du volet en jeu : amis | discord
  const enCours = new Map(); // identifiant (flatpak ou apt) → { part, texte }
  const infos = new WeakMap(); // tuile → ce que le fond en montre
  const couches = []; // fenêtres ouvertes par-dessus la page
  const u = () => parseFloat(getComputedStyle(document.body).fontSize) || 16;

  // Les derniers jeux lancés, le plus récent d'abord ; les favoris.
  const lire = (cle, defaut) => { try { return JSON.parse(localStorage.getItem(cle)) || defaut; } catch { return defaut; } };
  const derniers = lire("console.derniers", []);
  const favoris = new Set(lire("console.favoris", []));
  function retenir(origine, id) {
    const c = `${origine}|${id}`;
    const i = derniers.indexOf(c);
    if (i >= 0) derniers.splice(i, 1);
    derniers.unshift(c);
    derniers.length = Math.min(derniers.length, 30);
    localStorage.setItem("console.derniers", JSON.stringify(derniers));
  }
  function basculerFavori(b) {
    const c = `${b.origine}|${b.id}`;
    if (favoris.has(c)) favoris.delete(c); else favoris.add(c);
    localStorage.setItem("console.favoris", JSON.stringify([...favoris]));
    return favoris.has(c);
  }

  // ------------------------------------------- affichage et confort
  // Retenus sur ce PC, appliqués avant le premier dessin ; le petit clavier
  // (petit-clavier.js) lit les mêmes.
  const CONFORT = { taille: "normale", contraste: false, animations: true, cadre: "bleu", souris: 100, rond: 100, vibrations: true, steamPret: true, ...lire("console.confort", {}) };
  function appliquerConfort() {
    const r = document.documentElement.dataset;
    r.taille = CONFORT.taille;
    r.contraste = CONFORT.contraste ? "fort" : "normal";
    r.animations = CONFORT.animations ? "oui" : "non";
    r.cadre = CONFORT.cadre;
    r.vibrations = CONFORT.vibrations ? "oui" : "non";
    pont.appeler("console_souris_vitesse", { vitesse: CONFORT.souris }).catch(() => {});
    pont.appeler("console_souris_taille", { taille: CONFORT.rond }).catch(() => {});
  }
  function reglerConfort(cle, valeur, cleFocus) {
    CONFORT[cle] = valeur;
    localStorage.setItem("console.confort", JSON.stringify(CONFORT));
    appliquerConfort();
    dessinerReglages(cleFocus);
  }
  appliquerConfort();

  // ------------------------------------------------------------- le cadre
  function cadre() {
    D.fond = el("div.fond", el("div.fond-image"), el("div.fond-voile"));
    D.onglets = el("nav.onglets", { role: "tablist" },
      el("span.onglet-picto", picto("lb")),
      ...ONGLETS.map(([cle, titre, ic]) => el("button.onglet", {
        type: "button", role: "tab", "data-f": "", "data-cle": `onglet-${cle}`, "data-onglet": cle, "data-aide": "Ouvrir",
        onclick: () => allerA(cle),
      }, icone(ic), el("span", titre))),
      el("span.onglet-picto", picto("rb")));
    D.enCours = el("button.puce-jeu", { type: "button", hidden: true, "data-f": "", "data-cle": "barre-jeu", "data-aide": "Reprendre", onclick: () => reprendre() });
    D.amis = el("button.puce-amis", { type: "button", "data-f": "", "data-cle": "barre-amis", "data-aide": "Amis", onclick: () => panneauAmis() }, icone("amis"), el("span", "Amis"));
    D.manette = el("div.etat-manette");
    D.heure = el("div.heure");
    D.page = el("main.page", { id: "page" });
    D.aide = el("footer.aide");
    D.toasts = el("div.toasts", { "aria-live": "polite" });
    D.barre = el("header.barre",
      el("div.marque", icone("manette"), el("b", "grenOS"), el("span", "Console")),
      D.onglets,
      el("div.etats", pont.SIMULE ? el("span.pastille-maquette", { title: "Les lancements et installations sont simulés" }, "Maquette") : null, D.enCours, D.amis, D.manette, D.heure));
    document.body.append(D.fond, D.page, D.barre, D.aide, D.toasts);
    horloge();
    setInterval(horloge, 15000);
    etatManette();
  }

  function horloge() {
    D.heure.textContent = new Date().toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
  }

  function etatManette() {
    const m = entree.manettes;
    D.manette.classList.toggle("connectee", m.length > 0);
    D.manette.title = m.length ? m.map((g) => reveil.decrire(g).nom).join(", ") : "Appuie sur une touche de la manette";
    // Une icône seulement (verte si une manette est là) : la barre reste lisible.
    D.manette.replaceChildren(icone("manette"));
  }
  entree.surConnexion((g, branchee) => {
    setTimeout(etatManette, 50);
    // `null` : la première liste, à l'ouverture. Rien à annoncer.
    if (branchee !== null) toast(branchee ? `${reveil.decrire(g).nom} : prête.` : "Manette débranchée.");
    if (onglet === "reglages" && !couches.length) dessinerReglages();
  });
  entree.surSource(() => majAide());

  // Une page à redessiner parce que le cadre a changé de catégorie : un court
  // instant après, pour descendre vite dans la liste sans tout dessiner à chaque
  // pas. Un autre geste (droite, A…) n'attend pas.
  let enSuspens = null, minuteurSuspens = null;
  function bientot(faire) { clearTimeout(minuteurSuspens); enSuspens = faire; minuteurSuspens = setTimeout(toutDeSuite, 90); }
  function toutDeSuite() { clearTimeout(minuteurSuspens); const f = enSuspens; enSuspens = null; if (f) f(); }

  function majBarre() {
    D.enCours.hidden = !ouvert;
    if (ouvert) D.enCours.replaceChildren(el("i.point-vert"), el("span", ouvert.nom));
    const enLigne = amis ? amis.amis.filter((a) => a.etat !== "hors-ligne").length : 0;
    D.amis.replaceChildren(...[icone("amis"), enLigne ? el("span", String(enLigne)) : null].filter(Boolean));
    D.amis.title = enLigne ? `${enLigne} amis en ligne` : "Amis";
  }

  // Les amis arrivent après la page : rien n'attend jamais le réseau.
  async function chargerAmis() {
    const recus = await pont.appeler("console_amis", {}).catch(() => null);
    if (!recus) return;
    const change = JSON.stringify(recus) !== JSON.stringify(amis);
    amis = recus;
    if (!change) return;
    localStorage.setItem("console.amis", JSON.stringify(amis));
    majBarre();
    if (couches.length || clavier.ouvert) perimee = true;
    else if (onglet === "accueil") dessinerRangeeAmis();
    const haut = couches[couches.length - 1];
    if (haut && haut.surAmis) haut.surAmis();
    dessinerSection("amis");
  }

  /** Seulement la rangée des amis : le reste de l'accueil ne bouge pas. */
  function dessinerRangeeAmis() {
    const ancienne = D.page.querySelector('[data-groupe="amis"]');
    const neuve = rangeeAmis();
    if (!ancienne || !neuve) { dessiner(); return; }
    const cle = focus2.actuel && ancienne.contains(focus2.actuel) ? focus2.actuel.dataset.cle : null;
    const x = ancienne.querySelector(".piste")._x;
    ancienne.closest(".rangee").replaceWith(neuve);
    if (x) poserPiste(neuve.querySelector(".piste"), x);
    if (cle) focus2.poser(neuve.querySelector(`[data-cle="${CSS.escape(cle)}"]`) || neuve.querySelector("[data-f]"), { defiler: false });
  }

  // -------------------------------------------------------------- l'aide
  function majAide() {
    const n = focus2.actuel;
    if (clavier.ouvert || (couches.length && couches[couches.length - 1].sansAide)) { D.aide.hidden = true; return; }
    D.aide.hidden = false;
    const lignes = [["a", (n && n.dataset.aide) || "Choisir"]];
    if (couches.length || onglet !== "accueil") lignes.push(["b", "Retour"]);
    if (n && n._fiche) lignes.push(["x", n.dataset.x || "Détails"]);
    if (!couches.length) lignes.push(["y", "Rechercher"], ["lb", ""], ["rb", "Onglets"]);
    lignes.push(["vue", "Amis"], ["guide", "Menu"]);
    D.aide.replaceChildren(...lignes.map(([b, t]) => el("span.aide-geste", picto(b), t ? el("span", t) : null)));
  }

  // Le fond suit le jeu choisi — sauf dans les réglages, qui restent calmes.
  function fondDe(n) {
    const i = infos.get(n);
    if (!i || onglet === "reglages") return;
    const image = D.fond.querySelector(".fond-image");
    image.style.setProperty("--c1", i.couleurs[0]);
    image.style.setProperty("--c2", i.couleurs[1]);
    const fond = i.fond ? `url("${i.fond}")` : "none";
    if (image.dataset.fond === fond) return;
    image.dataset.fond = fond;
    image.classList.remove("visible");
    if (!i.fond) { image.style.backgroundImage = "none"; return; }
    const img = new Image();
    img.onload = () => { if (image.dataset.fond === fond) { image.style.backgroundImage = fond; image.classList.add("visible"); } };
    img.src = i.fond;
  }

  focus2.surChangement((n) => {
    fondDe(n);
    majAide();
    // Les réglages : la partie choisie à gauche s'affiche à droite, sans A.
    if (n.dataset.section && n.dataset.section !== section) { section = n.dataset.section; bientot(() => dessinerReglages()); }
    // La bibliothèque aussi : la catégorie choisie s'affiche, sans A.
    if (n.dataset.categorie && n.dataset.categorie !== rayon) { rayon = n.dataset.categorie; bientot(dessinerGrille); }
  });

  // ---------------------------------------------------- défiler au focus
  // Les rangées sont des carrousels (pas des boîtes qui défilent : elles
  // couperaient la tuile agrandie et sa lueur) ; la page défile en gardant
  // de la place sous la barre du haut et au-dessus de l'aide.
  function aligner(piste, n) {
    const largeur = piste.parentElement.clientWidth;
    const marge = u() * 1.6;
    const g = n.offsetLeft, d = g + n.offsetWidth;
    let x = piste._x || 0;
    const gauche = g > 0 ? marge : 0;
    if (g + x < gauche) x = gauche - g;
    if (d + x > largeur - marge) x = largeur - marge - d;
    x = Math.min(0, x);
    piste._x = x;
    piste.style.transform = `translateX(${x}px)`;
  }

  /** Remettre une rangée où elle était, sans la faire glisser. */
  function poserPiste(piste, x) {
    piste._x = x;
    piste.style.transition = "none";
    piste.style.transform = `translateX(${x}px)`;
    void piste.offsetWidth;
    piste.style.transition = "";
  }

  focus2.defileur = (n) => {
    const piste = n.closest(".piste");
    if (piste) aligner(piste, n);
    const boite = n.closest(".page, .defile");
    if (!boite) { n.scrollIntoView({ block: "nearest", inline: "nearest" }); return; }
    const comportement = entree.source === "souris" ? "auto" : "smooth";
    if (n.closest(".haut-de-page")) { boite.scrollTo({ top: 0, behavior: comportement }); return; }
    const cible = n.closest(".rangee") || n;
    const r = cible.getBoundingClientRect();
    const b = boite.getBoundingClientRect();
    const surPage = boite === D.page;
    const haut = b.top + (surPage ? D.barre.offsetHeight : 0) + u() * 1.6;
    const bas = b.bottom - (surPage ? D.aide.offsetHeight : 0) - u() * 1.6;
    let dy = 0;
    if (r.height > bas - haut) {
      const t = n.getBoundingClientRect();
      if (t.top < haut) dy = t.top - haut; else if (t.bottom + u() * 2.5 > bas) dy = t.bottom + u() * 2.5 - bas;
    } else if (r.top < haut) dy = r.top - haut;
    else if (r.bottom > bas) dy = r.bottom - bas;
    if (dy) boite.scrollBy({ top: dy, behavior: comportement });
  };

  // La molette fait glisser une rangée, pour qui joue à la souris.
  document.addEventListener("wheel", (e) => {
    const piste = e.target.closest && e.target.closest(".piste");
    if (!piste || !(e.shiftKey || Math.abs(e.deltaX) > Math.abs(e.deltaY))) return;
    e.preventDefault();
    const min = Math.min(0, piste.parentElement.clientWidth - piste.scrollWidth - u() * 1.6);
    piste._x = Math.max(min, Math.min(0, (piste._x || 0) - (e.deltaX || e.deltaY)));
    piste.style.transform = `translateX(${piste._x}px)`;
  }, { passive: false });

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

  const memeJeu = (a, origine, id) => !!a && a.origine === origine && a.id === id;

  /** Jouer : si un autre jeu est ouvert, on demande avant de le fermer. */
  async function jouer(origine, id, nom, appid) {
    if (memeJeu(ouvert, origine, id)) { reprendre(); return; }
    // Un jeu en nuage ne prend rien ici : il ne gêne pas le suivant.
    if (ouvert && ouvert.origine !== "nuage") {
      const ancien = ouvert;
      const choix = await dialogue({
        titre: `${ancien.nom} est encore ouvert`,
        texte: `Pour lancer ${nom}, grenOS ferme ${ancien.nom}. Ce qui n'est pas sauvegardé dans ${ancien.nom} sera perdu.`,
        boutons: [["fermer", `Fermer ${ancien.nom} et lancer ${nom}`, "principal"], ["revenir", `Revenir à ${ancien.nom}`], ["annuler", "Annuler"]],
      });
      if (choix === "revenir") { reprendre(); return; }
      if (choix !== "fermer") return;
      if (!await fermerJeu({ demander: false })) return;
    }
    // Le chargement d'abord : un jeu déjà prêt peut s'afficher avant même que
    // le lanceur ait répondu, et son chargement serait resté pour toujours.
    const moi = ++essai;
    const debut = Date.now();
    ouvert = { origine, id, nom, appid: appid || (origine === "steam" ? id : null), depuis: debut };
    majBarre();
    charger(`Lancement de ${nom}`, { appid: ouvert.appid, jeu: true, nom, origine, cle: `${origine}|${id}` });
    entree.vibrer(120, 0.5);
    try {
      // Avant de lancer : Rust note les fenêtres déjà là, pour reconnaître celle du jeu.
      await pont.appeler("console_suivre", { origine, id }).catch(() => {});
      if (moi !== essai) return; // annulé entre-temps
      const r = await pont.appeler("lance_jouer", { origine, id });
      retenir(origine, id);
      if (moi !== essai || !pont.SIMULE) return;
      if (attente && r && r.geste) attente.noeud.querySelector(".cs-gestes").before(el("p.geste", el("span", "Simulé — grenOS ferait : "), el("code", r.geste)));
      setTimeout(() => { if (moi === essai && attente) etape(1); }, 1600);
      setTimeout(() => { if (moi === essai && attente) { charge(true); enJeu(); } }, 3600);
    } catch (e) {
      if (moi !== essai) return;
      ouvert = null;
      majBarre();
      pont.appeler("console_oublier", {}).catch(() => {});
      charge();
      toast(String(e.message || e));
    }
  }

  // --------------------------------------------- le chargement de la Console
  // Un anneau de lumière autour du jeu, ses étapes, et le temps qu'il met
  // d'habitude sur ce PC. Il reste tant que Rust n'a pas vu la fenêtre attendue
  // (suivi.rs) — Steam et Epic travaillent derrière, on ne les voit pas. Le
  // bouton Xbox y ouvre un menu, à tout moment : annuler, voir, attendre ailleurs.
  let attente = null; // { noeud, note, jeu, nom, cle, debut, menu, minuteurs }
  let essai = 0; // chaque lancement a son numéro : annulé, il ne compte plus
  const durees = lire("console.durees", {});
  const LANCEURS = { steam: "Steam", epic: "Epic Games", heroic: "Heroic" };
  const lanceurDe = (origine) => LANCEURS[String(origine || "").split("-")[0]] || null;
  const ASTUCES = [
    [["guide"], "Pendant un jeu, le bouton Xbox ouvre le volet : tes amis, Discord, ta musique."],
    [["vue"], "Le bouton Vue montre tes amis. X sur l'un d'eux pour lui écrire."],
    [["y"], "Y cherche un jeu, depuis n'importe quel onglet."],
    [["guide"], "Pour éteindre ou mettre en veille : bouton Xbox, tout en bas du menu."],
    [["x"], "X sur un jeu ouvre ses détails : favoris, page Steam…"],
  ];

  function charger(titre, { appid, jeu = false, nom = "", origine = "", cle = "" } = {}) {
    if (attente) charge();
    while (couches.length) fermerCouche(couches[couches.length - 1].noeud);
    document.body.classList.remove("superpose");
    const note = el("div.cs-note", { "aria-live": "polite" });
    const lanceur = lanceurDe(origine);
    const etapes = jeu ? el("ol.cs-etapes", ...[lanceur ? `${lanceur} prépare le jeu` : "Préparation", "Le jeu démarre", "À toi de jouer"].map((t, k) => el(`li${k ? "" : ".actif"}`, t))) : null;
    const astuce = el("div.cs-astuce");
    let tour = Math.floor(Math.random() * ASTUCES.length);
    const montrerAstuce = () => { const [p, t] = ASTUCES[tour++ % ASTUCES.length]; astuce.replaceChildren(el("span", ...p.map(picto), t)); };
    montrerAstuce();
    const n = el("div.couche.lancement", { style: appid ? `--art:url("${art.heros(appid)}")` : "" },
      el("div.lancement-centre",
        anneau({ image: appid ? art.portrait(appid) : null, lettre: nom ? nom.slice(0, 1).toUpperCase() : null }),
        el("h2", titre), etapes, note,
        el("div.cs-gestes", el("span", picto("guide"), jeu ? "Annuler, ou voir ce qui se passe" : "Annuler"))),
      astuce);
    const c = ouvrirCouche(n, { focus: false });
    c.sansAide = true;
    c.attente = true;
    const minuteurs = [setInterval(montrerAstuce, 7000)];
    attente = { noeud: n, note, jeu, nom, cle, debut: Date.now(), menu: null, minuteurs, vu: false };
    // Le temps habituel de ce jeu sur ce PC : l'anneau se remplit à ce rythme.
    const prevu = durees[cle];
    if (prevu) {
      note.textContent = `Environ ${prevu} s d'habitude`;
      const piste = n.querySelector(".cs-piste");
      piste.classList.add("mesure");
      minuteurs.push(setInterval(() => piste.style.setProperty("--part", `${Math.min(96, (Date.now() - attente.debut) / (prevu * 10))}%`), 250));
    }
    majAide();
  }

  function etape(k) {
    if (!attente) return;
    [...attente.noeud.querySelectorAll(".cs-etapes li")].forEach((l, i) => { l.className = i < k ? "fait" : i === k ? "actif" : ""; });
  }

  /** Le chargement s'efface. `pret` : le jeu est là, on retient son temps. */
  function charge(pret = false) {
    if (!attente) return;
    const a = attente;
    attente = null;
    a.minuteurs.forEach(clearInterval);
    const s = Math.round((Date.now() - a.debut) / 1000);
    // Une attente coupée par une question ne dit rien du temps habituel.
    if (pret && a.jeu && !a.vu && s >= 2 && s < 300) { durees[a.cle] = s; localStorage.setItem("console.durees", JSON.stringify(durees)); }
    if (a.menu) fermerCouche(a.menu);
    fermerCouche(a.noeud);
    if (!couches.length) dessiner();
  }

  /** Le bouton Xbox pendant un chargement. */
  function menuAttente() {
    if (!attente) return;
    const a = attente;
    if (a.menu) { fermerCouche(a.menu); a.menu = null; return; }
    const lanceur = a.jeu && ouvert ? lanceurDe(ouvert.origine) : null;
    const choix = (cle, ic, texte, faire, genre = "") => el(`button.bouton${genre}`, { type: "button", "data-f": "", "data-cle": `at-${cle}`, "data-aide": "Choisir", onclick: () => { fermer(); faire(); } }, icone(ic), texte);
    const fermer = () => { fermerCouche(n); if (a.menu === n) a.menu = null; };
    const n = el("div.couche.dialogue.devant", { role: "dialog", "aria-label": a.nom || "Chargement" },
      el("div.dialogue-boite", el("h2", a.jeu ? `${a.nom} se lance` : `${a.nom} s'ouvre`),
        el("div.dialogue-boutons", { "data-groupe": "dialogue" },
          choix("attendre", "jouer", "Continuer d'attendre", () => {}, ".principal"),
          choix("annuler", "croix", a.jeu ? "Annuler le lancement" : "Annuler", annulerLancement, ".danger"),
          lanceur ? choix("voir", "ecran", `Voir ce que fait ${lanceur}`, () => { a.vu = true; pont.appeler("console_attente_voir", {}).catch((e) => toast(String(e.message || e))); }) : null,
          a.jeu ? choix("accueil", "maison", "Attendre depuis l'accueil", () => { charge(); toast("Le jeu s'ouvrira tout seul dès qu'il sera prêt."); }) : null)));
    a.menu = n;
    const c = ouvrirCouche(n);
    c.annuler = fermer;
    c.menuAttente = true;
  }

  function annulerLancement() {
    if (!attente) return;
    const { jeu, nom } = attente;
    essai++;
    if (jeu) { ouvert = null; majBarre(); }
    pont.appeler("console_annuler", {}).catch(() => {});
    charge();
    toast(jeu ? `Lancement de ${nom} annulé.` : `${nom} : annulé.`);
  }

  /** Ce que Rust voit pendant qu'on attend une fenêtre (suivi.rs). */
  pont.ecouter("console-attente", ({ etat, nom }) => {
    const enJeuAttendu = attente && attente.jeu;
    if (etat === "ouverture") charger(`Ouverture de ${nom}`, { nom });
    else if (etat === "suite") { if (ouvert && !attente) { charger(`Lancement de ${ouvert.nom}`, { appid: ouvert.appid, jeu: true, nom: ouvert.nom, origine: ouvert.origine }); attente.vu = true; etape(1); } }
    else if (etat === "demarre") { if (enJeuAttendu) etape(1); }
    else if (etat === "pret") { if (ouvert && enJeuAttendu) ouvert.depuis = Date.now(); charge(true); }
    else if (etat === "reponse" && enJeuAttendu) { attente.vu = true; attente.note.textContent = "Il attend une réponse avant de lancer le jeu."; }
    else if (etat === "echec") { charge(); toast("Rien ne s'est ouvert. Réessaie."); }
    else if (etat === "lent" && enJeuAttendu) attente.note.textContent = "C'est plus long que d'habitude : une mise à jour, ou un premier lancement.";
  });

  /** Le jeu a l'écran. Dans grenOS, la fenêtre de la Console se cache :
   *  le jeu est dessous. Le bouton Xbox la fait revenir, sans fermer le jeu. */
  function enJeu() {
    if (!ouvert) return;
    if (!pont.SIMULE) { pont.appeler("console_cacher", {}).catch(() => {}); return; }
    const n = el("div.couche.en-jeu", { style: ouvert.appid ? `--art:url("${art.heros(ouvert.appid)}")` : "" },
      el("div.en-jeu-centre",
        el("span.etiquette", "Maquette — le jeu serait ici"),
        el("h1", ouvert.nom),
        el("p", "Appuie sur le bouton Xbox (ou Début au clavier) pour revenir à la Console. Le jeu reste ouvert.")),
      el("button.en-jeu-retour", { type: "button", "data-f": "", "data-cle": "retour-console", "data-aide": "Revenir à la Console", onclick: () => geste("guide") }, picto("guide"), "Revenir à la Console"));
    const c = ouvrirCouche(n);
    c.sansAide = true;
    c.enJeu = true;
    majAide();
  }

  // ------------------------------------------------- le volet en jeu
  // Le bouton Xbox pendant un jeu : pas le menu entier, un volet à gauche
  // (le jeu en cours, reprendre, le menu principal…) et, à droite, les amis
  // ou le serveur Discord. Le milieu reste vide : on voit le jeu à travers
  // (la fenêtre est transparente, picom compose). B ou Xbox : on rejoue.
  function superposer() {
    if (couches.some((c) => c.superpose)) return;
    // Rien d'autre ne doit rester devant le jeu.
    if (!pont.SIMULE) { clavier.fermer(); while (couches.length) fermerCouche(couches[couches.length - 1].noeud); }
    document.body.classList.add("superpose");
    const minutes = ouvert && ouvert.depuis ? Math.max(1, Math.round((Date.now() - ouvert.depuis) / 60000)) : null;
    const entreeVolet = (cle, ic, texte, faire, aide) => el("button.volet-entree", { type: "button", "data-f": "", "data-cle": cle, "data-aide": aide || texte, onclick: faire }, icone(ic), el("span", texte));
    const droiteNoeud = el("aside.volet-droit.defile");
    // Le petit bouton Discord : ouvert, en vocal, micro coupé ou non.
    const discordNoeud = el("div.volet-discord", { "data-groupe": "volet-discord", hidden: true });
    const remplirDiscord = (d) => {
      if (!d || !document.body.contains(discordNoeud)) return;
      discordNoeud.hidden = !d.ouvert;
      if (!d.ouvert) return;
      const garde = focus2.actuel && discordNoeud.contains(focus2.actuel) ? focus2.actuel.dataset.cle : null;
      discordNoeud.replaceChildren(...[
        el("button.discord-voir", { type: "button", "data-f": "", "data-cle": "v-discord", "data-aide": "Voir Discord", onclick: () => ouvrirDepuisLeJeu({ cle: "discord", nom: "Discord" }) },
          el("span.discord-logo", { "aria-hidden": "true" }, "D"), el("div", el("b", "Discord"), el("small", d.vocal ? (d.muet ? "En vocal · micro coupé" : "En vocal") : "Ouvert"))),
        d.vocal ? el(`button.discord-micro${d.muet ? ".coupe" : ""}`, { type: "button", "data-f": "", "data-cle": "v-micro", "data-aide": d.muet ? "Rendre le micro" : "Couper le micro", "aria-pressed": String(d.muet), "aria-label": d.muet ? "Rendre le micro" : "Couper le micro",
          onclick: () => pont.appeler("console_discord_micro", {}).then(remplirDiscord).catch((e) => toast(String(e.message || e))) }, icone(d.muet ? "micro-coupe" : "micro")) : null,
      ].filter(Boolean));
      const f = garde && discordNoeud.querySelector(`[data-cle="${garde}"]`);
      if (f) focus2.poser(f, { defiler: false });
    };
    let n = null;
    n = el("div.couche.volet-jeu", { role: "dialog", "aria-label": "En jeu" },
      el("aside.volet-gauche",
        el("div.volet-tete", el("div.marque", icone("manette"), el("b", "grenOS")), el("span.heure-volet", D.heure.textContent)),
        ouvert ? el("div.volet-jeu-carte", { style: ouvert.appid ? `--art:url("${art.bandeau(ouvert.appid)}")` : "" },
          el("small", "En cours"), el("b", ouvert.nom), minutes ? el("span", `depuis ${duree(minutes)}`) : null) : null,
        el("nav.volet-menu", { "data-groupe": "volet-menu" },
          entreeVolet("v-reprendre", "jouer", ouvert ? `Reprendre ${ouvert.nom}` : "Reprendre", () => fermerVolet(true), "Reprendre"),
          entreeVolet("v-menu", "maison", "Menu principal", () => fermerVolet(false)),
          entreeVolet("v-arriere", "grille", "En arrière-plan", () => { fermerVolet(false); panneauArriere(); }),
          entreeVolet("v-amis", "amis", "Tous mes amis", () => { fermerVolet(false); panneauAmis(); }),
          ouvert ? entreeVolet("v-fermer", "croix", `Fermer ${ouvert.nom}`, async () => { fermerVolet(false); await fermerJeu(); }) : null,
          entreeVolet("v-bureau", "bureau", "Revenir sur grenOS", () => { fermerVolet(false); bureau(); }),
          entreeVolet("v-veille", "lune", "Mettre en veille", () => { fermerVolet(false); veille(); }),
          entreeVolet("v-eteindre", "eteindre", "Éteindre le PC", () => { fermerVolet(false); eteindre(); })),
        discordNoeud,
        el("div.volet-applis", { "data-groupe": "volet-applis" },
          ...applications.filter((a) => ["spotify", "youtube", "discord"].includes(a.cle)).map((a) => el("button.volet-appli", { type: "button", "data-f": "", "data-cle": `v-app-${a.cle}`, "data-aide": "Ouvrir", "aria-label": `Ouvrir ${a.nom}`,
            style: `--c:${COULEURS_APPLIS[a.cle][1]}`, onclick: () => ouvrirDepuisLeJeu(a) }, el("i", { "aria-hidden": "true" }, a.nom.slice(0, 1)), el("span", a.nom))),
          el("button.volet-appli", { type: "button", "data-f": "", "data-cle": "v-web", "data-aide": "Ouvrir", onclick: () => { fermerVolet(false); navigateur(); } }, el("i", icone("globe")), el("span", "Web"))),
        el("div.volet-aide", el("span", picto("b"), "Rejouer"), el("span", picto("lb"), picto("rb"), "Amis · Discord"))),
      droiteNoeud);
    const remplirDroite = () => {
      const onglets = el("div.volet-onglets",
        el(`span${droite === "amis" ? ".actif" : ""}`, "Amis"), el(`span${droite === "discord" ? ".actif" : ""}`, "Discord"));
      if (droite === "amis") {
        const enLigne = (amis ? amis.amis : []).filter((a) => a.etat !== "hors-ligne").sort((a, b) => ORDRE_AMI[a.etat] - ORDRE_AMI[b.etat]);
        droiteNoeud.replaceChildren(onglets,
          ...(enLigne.length ? enLigne.map((a) => el("button.ligne-ami.compacte", { type: "button", "data-f": "", "data-cle": `va-${a.id}`, "data-aide": "Écrire", onclick: () => ecrireAmi(a) },
            avatar(a), el("div", el("b", a.pseudo), el("small", statutAmi(a)))))
            : [el("p.indice", amis && amis.comptes.some((c) => c.connecte) ? "Personne en ligne pour l'instant." : "Connecte-toi dans Steam : tes amis apparaîtront ici.")]));
      } else {
        const d = discord;
        const s = serveurDiscord();
        if (s && !d.nom) {
          droiteNoeud.replaceChildren(onglets,
            el("div.discord-tete", el("span.discord-logo", "D"), el("div", el("b", s.nom), el("small", `${s.en_ligne} en ligne`))),
            el("p.indice", "Pour voir qui est là et dans quel salon, active le widget du serveur (Paramètres du serveur → Widget)."));
          return;
        }
        if (!d || !d.nom) {
          droiteNoeud.replaceChildren(onglets, el("p.indice", (d && d.message) || "Chargement de Discord…"));
          return;
        }
        const vocal = {};
        d.membres.filter((m) => m.salon).forEach((m) => { (vocal[m.salon] = vocal[m.salon] || []).push(m); });
        droiteNoeud.replaceChildren(onglets,
          el("div.discord-tete", el("span.discord-logo", "D"), el("div", el("b", d.nom), el("small", `${d.en_ligne} en ligne`))),
          ...Object.entries(vocal).map(([salon, ms]) => el("div.discord-salon", el("small", `🔊 ${salon}`), ...ms.map((m) => el("span.discord-membre", { "data-statut": m.statut }, el("i"), m.pseudo)))),
          el("div.discord-liste", ...d.membres.map((m) => el("div.discord-membre-ligne", { "data-statut": m.statut }, el("i"), el("b", m.pseudo), m.jeu ? el("small", `Joue à ${m.jeu}`) : null))));
      }
    };
    remplirDroite();
    const c = ouvrirCouche(n, { focus: false });
    c.superpose = true;
    c.sansAide = true;
    c.basculer = () => { droite = droite === "amis" ? "discord" : "amis"; remplirDroite(); if (!document.body.contains(focus2.actuel)) focus2.poser(n.querySelector('[data-cle="v-reprendre"]'), { defiler: false }); if (droite === "discord") chargerDiscord().then(remplirDroite); };
    focus2.poser(n.querySelector('[data-cle="v-reprendre"]'), { defiler: false });
    majAide();
    formeVolet();
    const voirDiscord = () => pont.appeler("console_discord_ici", {}).then(remplirDiscord).catch(() => {});
    voirDiscord();
    const suivre = setInterval(() => { if (document.body.contains(n)) voirDiscord(); else clearInterval(suivre); }, 3000);
    if (droite === "discord" || !discord) chargerDiscord().then(() => { if (document.body.contains(n)) remplirDroite(); });
  }

  /** La fenêtre prend la forme des panneaux (et des messages) : entre eux, le
   *  jeu, toujours visible. C'est aussi ce qui la montre, la première fois. */
  function formeVolet() {
    const c = couches.find((x) => x.superpose);
    if (pont.SIMULE || !c) return;
    // La place finale des panneaux, pas celle de leur glissement.
    const zones = [...c.noeud.querySelectorAll("aside")].map((a) => [a.offsetLeft, a.offsetTop, a.offsetWidth, a.offsetHeight]);
    for (const t of D.toasts.children) { const r = t.getBoundingClientRect(); zones.push([r.x, r.y, r.width, r.height]); }
    pont.appeler("console_volet_forme", { panneaux: zones.map((z) => z.map((v) => Math.round(v * devicePixelRatio))) }).catch(() => {});
  }
  window.addEventListener("resize", formeVolet);

  async function chargerCompteDiscord() {
    compteDiscord = await pont.appeler("console_discord_compte", {}).catch(() => compteDiscord);
  }

  /** Le serveur choisi, vu par le compte relié. */
  const serveurDiscord = () => discord && compteDiscord.serveurs.find((s) => s.id === discord.serveur);

  async function chargerDiscord() {
    discord = await pont.appeler("console_discord", {}).catch(() => discord);
    // Sans widget, le compte relié dit au moins combien ils sont.
    if (discord && discord.serveur && !discord.nom) await chargerCompteDiscord();
  }

  /** Depuis le volet : Discord ou Spotify par-dessus le jeu, qui reste ouvert. */
  function ouvrirDepuisLeJeu(a) {
    const c = couches.find((x) => x.superpose);
    if (!pont.SIMULE && c) { fermerCouche(c.noeud); document.body.classList.remove("superpose"); }
    ouvrirApplication(a);
  }

  /** Fermer le volet : rejouer (la Console se recache), ou rester au menu. */
  function fermerVolet(rejouer) {
    const c = couches.find((x) => x.superpose);
    if (c) fermerCouche(c.noeud);
    document.body.classList.remove("superpose");
    if (rejouer) {
      if (!pont.SIMULE) pont.appeler("console_cacher", {}).catch(() => {});
      return;
    }
    // Le menu principal : la fenêtre redevient entière, et prend le focus.
    if (!pont.SIMULE) pont.appeler("console_montrer", {}).catch(() => {});
    // Dans la maquette, on quitte aussi l'écran du jeu.
    while (couches.length) fermerCouche(couches[couches.length - 1].noeud);
    onglet = "accueil";
    dessiner(ouvert ? "heros-reprendre" : null);
  }

  function reprendre() {
    if (!ouvert) return;
    while (couches.length) fermerCouche(couches[couches.length - 1].noeud);
    enJeu();
  }

  /** Fermer le jeu ouvert. Vrai s'il l'est ; s'il résiste, on le dit et il reste « en cours ». */
  async function fermerJeu({ demander = true } = {}) {
    if (!ouvert) return true;
    const jeu = ouvert;
    if (jeu.origine === "nuage") {
      ouvert = null;
      majBarre();
      toast(`${jeu.nom} se joue en nuage : ferme sa fenêtre quand tu veux.`);
      if (!couches.length) dessiner();
      return true;
    }
    if (demander) {
      const choix = await dialogue({ titre: `Fermer ${jeu.nom} ?`, texte: "Ce qui n'est pas sauvegardé dans le jeu sera perdu.", boutons: [["fermer", `Fermer ${jeu.nom}`, "danger"], ["annuler", "Annuler"]] });
      if (choix !== "fermer") return false;
    }
    toast(`Fermeture de ${jeu.nom}…`);
    try {
      const r = await pont.appeler("console_fermer_jeu", { origine: jeu.origine, id: jeu.id });
      ouvert = null;
      majBarre();
      toast(`${jeu.nom} est fermé.`, r && r.geste);
      if (!couches.length) dessiner();
      return true;
    } catch (e) {
      toast(String(e.message || e));
      return false;
    }
  }

  /** Le bureau grenOS : la Console se met de côté, elle reste ouverte. */
  function bureau() {
    while (couches.length) fermerCouche(couches[couches.length - 1].noeud);
    const chargement = el("div.couche.chargement-bureau",
      el("div.lancement-centre", anneau({ ic: "bureau" }), el("h2", "Retour sur grenOS"), el("p.geste", "Le stick déplace un petit rond, A clique. Le bouton Xbox te ramène ici.")));
    const c = ouvrirCouche(chargement, { focus: false });
    c.sansAide = true;
    majAide();
    setTimeout(async () => {
      // Le bureau d'abord, puis on s'efface : jamais d'écran vide entre les deux.
      const r = await pont.appeler("console_bureau", {}).catch(() => null);
      fermerCouche(chargement);
      if (!pont.SIMULE) return;
      const APPS = [["Fichiers", "dossier"], ["GrenPlace", "sac"], ["GrenLaunch", "manette"], ["Navigateur", "globe"], ["Paramètres", "reglages"], ["Terminal", "terminal"]];
      const n = el("div.couche.bureau-simule",
        el("div.bureau-note", el("b", "Le bureau grenOS"), el("span", "Simulé dans la maquette. La Console reste ouverte derrière : bouton Xbox (ou Début) pour y revenir."),
          r && r.geste ? el("code", r.geste) : null),
        el("div.bureau-dock", { "data-groupe": "dock" }, ...APPS.map(([nom, ic]) => el("button.app-dock", { type: "button", "data-f": "", "data-cle": `app-${nom}`, "data-aide": "Ouvrir",
          onclick: () => toast(`Simulé : ${nom} s'ouvrirait.`) }, icone(ic), el("span", nom))),
          el("button.app-dock.console", { type: "button", "data-f": "", "data-cle": "app-console", "data-aide": "Revenir", onclick: () => geste("guide") }, icone("manette"), el("span", "Console"))));
      const cb = ouvrirCouche(n);
      cb.bureau = true;
      cb.sansAide = true;
      majAide();
    }, pont.SIMULE ? 900 : 60);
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
      // Steam demande où l'installer : on le montre, avec le petit rond.
      await pont.appeler("console_lanceur", { cle: "steam", ouvrir: false });
      const r = await pont.appeler("lance_steam_installer", { appid: Number(appid) });
      toast(`Steam s'ouvre sur l'installation de ${nom}. Le jeu apparaîtra ici dès qu'il sera prêt.`, r && r.geste);
    } catch (e) { toast(String(e.message || e)); }
  }

  async function ouvrirPlateforme(plateforme, message) {
    try {
      const r = await pont.appeler("console_lanceur", { cle: plateforme, ouvrir: true });
      toast(message, r && r.geste);
    } catch (e) { toast(String(e.message || e)); }
  }

  /** L'action principale d'un jeu du catalogue — la même logique que lance.js. */
  function actionCatalogue(j) {
    const p = (id) => enCours.get(id);
    if (j.etat === "indisponible") return { texte: "Pas sur Linux", icone: "cadenas", inactif: true };
    if (j.source === "nuage") return { texte: "Jouer en nuage", icone: "nuage", faire: () => jouer("nuage", j.adresse, j.nom, j.steam) };
    if (j.installe) {
      if (j.source === "steam") return { texte: "Jouer", icone: "jouer", faire: () => jouer("steam", String(j.steam), j.nom) };
      if (j.source === "flatpak") return { texte: "Jouer", icone: "jouer", faire: () => jouer("flatpak", j.identifiant, j.nom) };
      if (j.source === "epic") return { texte: "Jouer", icone: "jouer", faire: () => jouer("epic", j.identifiant, j.nom, j.steam) };
      if (j.source === "heroic") {
        const parSteam = vue.bibliotheque.find((b) => b.origine === "steam" && b.id === String(j.steam));
        const parEpic = vue.bibliotheque.find((b) => b.origine === "epic" && b.id.endsWith(`:${j.identifiant}`));
        return { texte: "Jouer", icone: "jouer", faire: () => parSteam ? jouer("steam", parSteam.id, j.nom) : parEpic ? jouer("epic", parEpic.id, j.nom, j.steam) : jouer("heroic-legendary", j.identifiant, j.nom, j.steam) };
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
  function tuile({ cle, nom, sous, couleurs, art: a, forme = "portrait", aide, fiche, faire, fond, progres, badge, classe, face }) {
    const t = el(`button.tuile.${forme}${classe ? "." + classe : ""}`, {
      type: "button", "data-f": "", "data-cle": cle, "data-aide": aide || "Choisir", onclick: faire, "aria-label": nom,
    },
    face || jaquette(nom, couleurs, a),
    badge ? el("span.tuile-badge", badge) : null,
    progres ? el("div.tuile-progres", el("i", { style: `width:${Math.max(3, progres.part)}%` })) : null,
    el("div.tuile-legende", el("b", nom), sous ? el("small", sous) : null));
    if (fiche) t._fiche = fiche;
    infos.set(t, { nom, couleurs, fond });
    return t;
  }

  function tuileBiblio(b, forme = "portrait") {
    const cat = catalogueDe(b);
    const couleurs = cat ? cat.couleurs : couleursDe(b.nom);
    const appid = appidDe(b);
    const sous = ORIGINES[b.origine] + (b.taille_go > 0.05 ? ` · ${b.taille_go.toFixed(1).replace(".", ",")} Go` : "");
    if (b.origine === "steam-compte") {
      return tuile({ cle: `compte-${b.id}`, nom: b.nom, sous, couleurs, art: artBiblio(b), forme, aide: "Installer",
        fond: art.heros(b.id), badge: "À installer", classe: "a-installer",
        fiche: () => ficheBiblio(b), faire: () => ficheBiblio(b) });
    }
    const estOuvert = memeJeu(ouvert, b.origine, b.id);
    return tuile({ cle: `biblio-${b.origine}-${b.id}`, nom: b.nom, sous, couleurs, art: artBiblio(b), forme, aide: estOuvert ? "Reprendre" : "Jouer",
      fond: appid ? art.heros(appid) : null, badge: estOuvert ? "En cours" : favoris.has(`${b.origine}|${b.id}`) ? "★" : null,
      fiche: () => ficheBiblio(b), faire: () => jouer(b.origine, b.id, b.nom, appid) });
  }

  function tuileCatalogue(j, forme = "paysage") {
    const [, etat] = ETATS[j.etat];
    const a = { couverture: j.steam ? (forme === "portrait" ? art.portrait(j.steam) : art.bandeau(j.steam)) : null,
      logo: j.logo || (j.source === "flatpak" ? art.icone(j.identifiant) : null) };
    const act = actionCatalogue(j);
    const prix = j.installe ? "Installé" : /Gratuit|Libre/.test(j.genre) ? "Gratuit" : j.etat === "nuage" ? "Nuage" : null;
    return tuile({ cle: `jeu-${j.cle}`, nom: j.nom, sous: `${etat} · ${j.genre.split(" · ")[0]}`, couleurs: j.couleurs, art: a, forme,
      aide: "Voir", fond: j.steam ? art.heros(j.steam) : null, progres: act.progres, badge: prix,
      fiche: () => ficheCatalogue(j), faire: () => ficheCatalogue(j) });
  }

  function tuilePlateforme(p) {
    const act = actionPlateforme(p);
    return tuile({ cle: `plateforme-${p.cle}`, nom: p.nom, sous: p.installe ? "Installée" : "À installer", couleurs: p.couleurs,
      art: { logo: p.source === "apt" ? null : art.icone(p.identifiant) }, forme: "carre", aide: act.texte,
      progres: act.progres, badge: p.installe ? "Installée" : null,
      fiche: () => fichePlateforme(p), faire: () => fichePlateforme(p) });
  }

  /** Le « jeu » qui ramène au bureau grenOS, avec ses applications. */
  function tuileBureau() {
    return tuile({ cle: "bureau", nom: "Revenir sur grenOS", sous: "Le bureau, tes applications", couleurs: ["#0b1020", "#1e3a8a"], forme: "portrait", aide: "Aller au bureau",
      classe: "speciale", faire: bureau,
      face: el("div.jaquette.face-bureau", el("div.mini-bureau", el("i"), el("i"), el("i"), el("i")), icone("bureau"), el("span.titre-jaquette", "Revenir sur grenOS")) });
  }

  /** Le navigateur : le web à la manette. */
  function tuileNavigateur() {
    return tuile({ cle: "navigateur", nom: "Navigateur", sous: "Le web à la manette", couleurs: ["#0b1220", "#0e7490"], forme: "carre", aide: "Ouvrir",
      classe: "speciale", faire: navigateur,
      face: el("div.jaquette.face-navigateur", icone("globe"), el("span.titre-jaquette", "Navigateur")) });
  }

  function tuileLien(cle, nom, sous, ic, faire, forme = "portrait") {
    return tuile({ cle, nom, sous, couleurs: ["#11141d", "#1b2030"], forme, aide: "Ouvrir", classe: "lien", faire,
      face: el("div.jaquette.face-lien", icone(ic), el("span", nom)) });
  }

  function rangee(titre, tuiles, cle, sous) {
    if (!tuiles.length) return null;
    return el("section.rangee", el("h2", titre, sous ? el("small", sous) : null),
      el("div.rangee-tuiles", { "data-groupe": cle }, el("div.piste", ...tuiles)));
  }

  // ------------------------------------------------------------- Accueil
  function bibliothequeTriee() {
    const rang = (b) => { const i = derniers.indexOf(`${b.origine}|${b.id}`); return i < 0 ? 999 : i; };
    return vue.bibliotheque.slice().sort((a, b) => rang(a) - rang(b) || a.nom.localeCompare(b.nom, "fr"));
  }

  function carteReprendre() {
    const biblio = bibliothequeTriee();
    let jeu = null, etiquette, actions;
    if (ouvert) {
      jeu = ouvert;
      etiquette = "En cours";
      actions = [
        el("button.bouton.principal", { type: "button", "data-f": "", "data-cle": "heros-reprendre", "data-aide": "Reprendre", onclick: reprendre }, icone("jouer"), "Reprendre"),
        el("button.bouton", { type: "button", "data-f": "", "data-cle": "heros-fermer", "data-aide": `Fermer ${ouvert.nom}`, onclick: () => fermerJeu() }, icone("croix"), `Fermer ${ouvert.nom}`),
      ];
    } else if (biblio.length && derniers.length) {
      const b = biblio[0];
      jeu = { nom: b.nom, appid: appidDe(b) };
      etiquette = "Reprendre";
      actions = [
        el("button.bouton.principal", { type: "button", "data-f": "", "data-cle": "heros-jouer", "data-aide": "Jouer", onclick: () => jouer(b.origine, b.id, b.nom, appidDe(b)) }, icone("jouer"), "Jouer"),
        el("button.bouton", { type: "button", "data-f": "", "data-cle": "heros-fiche", "data-aide": "Détails", onclick: () => ficheBiblio(b) }, icone("info"), "Détails"),
      ];
    }
    if (!jeu) {
      return el("section.heros.haut-de-page.accueil-vide",
        el("div.heros-texte", el("span.etiquette", "Bienvenue"), el("h1", "À quoi on joue ?"),
          el("p", "Tes jeux Steam, Epic, GOG et Flathub sont tous ici. A pour jouer, Y pour chercher.")));
    }
    return el("section.heros.haut-de-page", { style: jeu.appid ? `--art:url("${art.heros(jeu.appid)}")` : "" },
      el("div.heros-texte", el("span.etiquette", ouvert ? el("i.point-vert") : null, etiquette), el("h1", jeu.nom),
        el("div.heros-actions", { "data-groupe": "heros" }, ...actions)));
  }

  function pageAccueil() {
    const biblio = bibliothequeTriee();
    const recents = biblio.slice(0, 10).map((b) => tuileBiblio(b));
    const suggestions = vue.jeux.filter((j) => !j.installe && j.etat !== "indisponible" && j.steam).filter((_, i) => i % 9 === 3).slice(0, 5);
    return [
      carteReprendre(),
      rangee("Mes jeux", [...recents, tuileLien("tout-biblio", "Toute la bibliothèque", `${vue.bibliotheque.length} jeux`, "grille", () => allerA("bibliotheque")), tuileBureau()], "mes-jeux"),
      rangeeAmis(),
      rangeeApplications(),
      rangee("Pour toi", [...suggestions.map((j) => tuileCatalogue(j)), tuileLien("vers-boutique", "Ouvrir la Boutique", `${vue.jeux.filter((j) => j.etat !== "indisponible").length} jeux`, "sac", () => allerA("boutique"), "paysage")], "pour-toi", "dans la Boutique"),
    ];
  }

  // ----------------------------------------------------------------- amis
  const ETATS_AMI = { jeu: "En jeu", "en-ligne": "En ligne", absent: "Absent", "hors-ligne": "Hors ligne" };
  const ORDRE_AMI = { jeu: 0, "en-ligne": 1, absent: 2, "hors-ligne": 3 };

  function duree(min) {
    if (min < 60) return `${min} min`;
    if (min < 1440) return `${Math.round(min / 60)} h`;
    return `${Math.round(min / 1440)} j`;
  }

  function statutAmi(a) {
    if (a.etat === "jeu") return `Joue à ${a.jeu}${a.depuis ? ` · ${duree(a.depuis)}` : ""}`;
    if (a.etat === "en-ligne") return "En ligne";
    if (a.etat === "absent") return `Absent${a.depuis ? ` · ${duree(a.depuis)}` : ""}`;
    return a.depuis ? `Vu il y a ${duree(a.depuis)}` : "Hors ligne";
  }

  function avatar(a) {
    const [c1, c2] = couleursDe(a.pseudo);
    return el("span.avatar", { style: `--c1:${c1};--c2:${c2}`, "data-etat": a.etat },
      el("span", a.pseudo.replace(/[^\p{L}\p{N}]/gu, "").slice(0, 2).toUpperCase() || "?"),
      // L'image par-dessus les lettres : si elle ne vient pas, elles restent.
      a.avatar ? el("img", { src: a.avatar, alt: "", draggable: "false", onerror: (e) => e.target.remove() }) : null,
      el("i.plateforme", { "data-plateforme": a.plateforme }, a.plateforme === "steam" ? "S" : "E"));
  }

  function bulleAmi(a, cle) {
    const b = el("button.bulle-ami", { type: "button", "data-f": "", "data-cle": cle, "data-aide": "Voir", onclick: () => ficheAmi(a) },
      avatar(a), el("b", a.pseudo), el("small", statutAmi(a)));
    infos.set(b, { nom: a.pseudo, couleurs: couleursDe(a.pseudo), fond: a.appid ? art.heros(a.appid) : null });
    return b;
  }

  const steamConnecte = () => !!amis && amis.comptes.some((c) => c.plateforme === "steam" && c.connecte);
  const presents = () => (amis ? amis.amis : []).filter((a) => a.etat !== "hors-ligne").sort((a, b) => ORDRE_AMI[a.etat] - ORDRE_AMI[b.etat] || a.pseudo.localeCompare(b.pseudo, "fr"));

  function bulleGeste(cle, ic, titre, sous, faire) {
    return el("button.bulle-ami.tous", { type: "button", "data-f": "", "data-cle": cle, "data-aide": titre, onclick: faire },
      el("span.avatar.tous", icone(ic)), el("b", titre), el("small", sous));
  }

  function rangeeAmis() {
    if (!amis) return null;
    if (!steamConnecte()) return rangee("Amis", [bulleGeste("ami-connecter", "amis", "Retrouver mes amis", "Avec ton compte Steam", connecterSteam)], "amis");
    const visibles = presents();
    const bulles = visibles.map((a) => bulleAmi(a, `ami-${a.id}`));
    if (amis.amis.length) bulles.push(bulleGeste("ami-tous", "amis", "Tous mes amis", `${amis.amis.length} sur Steam`, () => panneauAmis()));
    bulles.push(bulleGeste("ami-ajouter", "plus", "Ajouter un ami", "Avec son code ami", ajouterAmi));
    const enJeu = visibles.filter((a) => a.etat === "jeu").length;
    return rangee("Amis", bulles, "amis", !visibles.length ? "personne en ligne pour l'instant" : enJeu ? `${enJeu} en jeu, ${visibles.length - enJeu} en ligne` : `${visibles.length} en ligne`);
  }

  /** Steam a tout : une fois connecté, ses amis arrivent ici sans rien taper. */
  async function connecterSteam() {
    if (vue && !vue.steam) {
      const choix = await dialogue({ titre: "Installer Steam ?", texte: "Tes amis viennent de ton compte Steam. Une fois Steam installé, connecte-toi, et c'est tout.", boutons: [["installer", "Installer Steam", "principal"], ["annuler", "Plus tard"]] });
      if (choix === "installer") installerFlatpak("com.valvesoftware.Steam", "Steam");
      return;
    }
    ouvrirPlateforme("steam", "Connecte-toi dans Steam : le plus rapide est le QR code, avec l'appli Steam de ton téléphone. Puis bouton Xbox : tes amis arrivent tout seuls.");
  }

  /** Lui écrire : sa discussion Steam s'ouvre, le petit clavier est prêt. */
  async function ecrireAmi(a) {
    const volet = couches.find((x) => x.superpose);
    if (!pont.SIMULE && volet) { fermerCouche(volet.noeud); document.body.classList.remove("superpose"); }
    try {
      await pont.appeler("console_ami_ecrire", { id: a.id, pseudo: a.pseudo });
      if (pont.SIMULE) navigateurSimule(`Discussion Steam avec ${a.pseudo}`);
    } catch (e) { toast(String(e.message || e)); }
  }

  /** Ajouter : son code, on montre à qui il est, Steam envoie l'invitation. */
  function ajouterAmi() {
    clavier.ouvrir({
      titre: "Le code ami", indice: "Dans son Steam : Amis → Ajouter un ami", max: 80, depart: "0-0",
      surValider: async (v) => {
        if (!v.trim()) return;
        try {
          const a = await pont.appeler("console_ami_chercher", { code: v });
          if (amis && amis.amis.some((x) => x.id === a.id)) { ficheAmi(amis.amis.find((x) => x.id === a.id)); toast(`${a.pseudo} est déjà ton ami.`); return; }
          const choix = await dialogue({ titre: `Ajouter ${a.pseudo} ?`, image: avatar(a), texte: "Steam lui envoie une invitation. Dès qu'il l'accepte, il apparaît ici.", boutons: [["ajouter", "Envoyer l'invitation", "principal"], ["annuler", "Annuler"]] });
          if (choix !== "ajouter") return;
          await pont.appeler("console_ami_ajouter", { id: a.id });
          toast(`Demande passée à Steam : ${a.pseudo} doit maintenant l'accepter.`);
        } catch (e) { toast(String(e.message || e)); }
      },
    });
  }

  const codeLisible = (code) => String(code).replace(/\B(?=(\d{3})+(?!\d))/g, " ");

  function panneauAmis() {
    if (couches.some((c) => c.noeud.classList.contains("panneau-amis"))) return;
    const panneau = el("div.panneau-lateral.defile");
    const n = el("div.couche.panneau-amis", { role: "dialog", "aria-label": "Amis" }, panneau);
    const ligne = (a) => {
      const b = el("button.ligne-ami", { type: "button", "data-f": "", "data-cle": `pa-${a.id}`, "data-aide": "Voir", "data-x": "Écrire", onclick: () => ficheAmi(a) },
        avatar(a), el("div", el("b", a.pseudo), el("small", statutAmi(a))), a.plateforme === "steam" ? null : el("span.marque-plateforme", "Epic"));
      if (a.plateforme === "steam") b._fiche = () => ecrireAmi(a);
      return b;
    };
    const remplir = () => {
      const garde = focus2.actuel && n.contains(focus2.actuel) ? focus2.actuel.dataset.cle : null;
      const liste = (amis ? amis.amis : []).slice().sort((a, b) => ORDRE_AMI[a.etat] - ORDRE_AMI[b.etat] || a.pseudo.localeCompare(b.pseudo, "fr"));
      const groupes = ["jeu", "en-ligne", "absent", "hors-ligne"].map((etat) => {
        const ceux = liste.filter((a) => a.etat === etat);
        return ceux.length ? el("section.groupe-amis", el("h3", `${ETATS_AMI[etat]} · ${ceux.length}`), ...ceux.map(ligne)) : null;
      }).filter(Boolean);
      const bouton = (cle, ic, texte, faire) => el("button.ligne-ami.geste-amis", { type: "button", "data-f": "", "data-cle": cle, "data-aide": "Ouvrir", onclick: faire }, el("span.avatar.tous", icone(ic)), el("div", el("b", texte)));
      const souci = amis && (amis.comptes.find((c) => c.plateforme === "steam") || {}).message;
      panneau.replaceChildren(...[
        el("div.panneau-tete", el("h2", "Amis"), amis && amis.moi ? el("small", "Ton code ami : ", el("b.code-ami", codeLisible(amis.moi.code)), " — donne-le pour qu'on t'ajoute.") : null),
        !amis ? el("p.indice-grand", "Un instant…") : null,
        amis && souci ? el("p.indice", souci) : null,
        ...groupes,
        amis && steamConnecte() && !liste.length ? el("p.indice", "Ta liste d'amis Steam est vide pour l'instant.") : null,
        amis ? el("section.groupe-amis", steamConnecte() ? bouton("pa-ajouter", "plus", "Ajouter un ami", ajouterAmi) : bouton("pa-connecter", "amis", vue.steam ? "Me connecter dans Steam" : "Installer Steam", connecterSteam)) : null,
        groupes.length ? el("div.arriere-aide", el("span", picto("a"), "Voir"), el("span", picto("x"), "Écrire"), el("span", picto("b"), "Retour")) : null,
      ].filter(Boolean));
      if (couches.length && couches[couches.length - 1].noeud === n) focus2.retrouver(garde);
    };
    n.addEventListener("click", (e) => { if (e.target === n) fermerCouche(n); });
    ouvrirCouche(n, { focus: false }).surAmis = remplir;
    remplir();
    chargerAmis();
  }

  function ficheAmi(a) {
    const jeuLocal = a.appid && vue.bibliotheque.find((b) => b.origine === "steam" && b.id === String(a.appid));
    const jeuCat = !jeuLocal && a.jeu && vue.jeux.find((j) => j.nom === a.jeu);
    const actions = [];
    if (a.plateforme === "steam") actions.push(boutonAction({ texte: `Écrire à ${a.pseudo}`, icone: "bulle", faire: () => ecrireAmi(a) }));
    else actions.push(boutonAction({ texte: "Ouvrir dans Epic", icone: "amis", faire: () => ouvrirPlateforme("epic", "Le lanceur Epic s'ouvre sur tes amis.") }));
    if (jeuLocal) actions.push(boutonAction({ texte: `Jouer à ${jeuLocal.nom}`, icone: "jouer", faire: () => jouer("steam", jeuLocal.id, jeuLocal.nom) }, "meme-jeu"));
    else if (jeuCat) actions.push(boutonAction({ texte: `Voir ${jeuCat.nom}`, icone: "sac", faire: () => ficheCatalogue(jeuCat) }, "voir-jeu"));
    const [c1, c2] = couleursDe(a.pseudo);
    ouvrirFiche(() => fiche({
      nom: a.pseudo, couleurs: [c1, c2], appid: a.appid, image: el("div.fiche-icone.ami", avatar(a)),
      etiquettes: [[a.etat === "jeu" || a.etat === "en-ligne" ? "ok" : "", ETATS_AMI[a.etat]], ["", a.plateforme === "steam" ? "Ami Steam" : "Ami Epic"]],
      texte: statutAmi(a), actions,
    }));
  }

  // --------------------------------------------------------- Bibliothèque
  // Des catégories, pas une seule grille : on trouve un jeu par ce qu'on
  // cherche (récent, favori, natif, gratuit…), pas seulement par son nom.
  function categories() {
    const cat = (b) => catalogueDe(b);
    const genre = (b, re) => { const c = cat(b); return !!c && re.test(c.genre); };
    const lance = (b) => derniers.includes(`${b.origine}|${b.id}`);
    const triee = bibliothequeTriee();
    const liste = [
      ["tout", "Tous mes jeux", "grille", () => true],
      ["favoris", "Favoris", "etoile", (b) => favoris.has(`${b.origine}|${b.id}`)],
      ["recents", "Joués récemment", "horloge", lance],
      ["nouveaux", "Jamais lancés", "eclair", (b) => !lance(b)],
      ["natif", "Natifs Linux", "coche", (b) => { const c = cat(b); return b.origine === "flatpak" || (!!c && c.etat === "natif"); }],
      ["proton", "Via Proton", "paquet", (b) => { const c = cat(b); return !!c && c.etat === "proton"; }],
      ["gratuits", "Gratuits", "cadeau", (b) => genre(b, /Gratuit|Libre/)],
      ["emulateurs", "Émulateurs", "manette", (b) => genre(b, /Émulation/)],
      ["steam", "Steam", "boutique", (b) => b.origine === "steam"],
      ["epic", "Epic", "boutique", (b) => b.origine === "epic" || b.origine === "heroic-legendary"],
      ["gog", "GOG", "boutique", (b) => b.origine === "heroic-gog"],
      ["flatpak", "Flathub", "paquet", (b) => b.origine === "flatpak"],
    ];
    return liste.map(([cle, titre, ic, garde]) => ({ cle, titre, ic, jeux: triee.filter(garde) }))
      .concat([{ cle: "compte", titre: "À installer (Steam)", ic: "nuage", jeux: vue.compte }])
      .filter((c) => c.cle === "tout" || c.cle === "favoris" || c.jeux.length);
  }

  function pageBibliotheque() {
    const cats = categories();
    const courante = cats.find((c) => c.cle === rayon) || cats[0];
    const nav = el("nav.categories", { "data-groupe": "categories", "data-entree": "actif" },
      ...cats.map((c) => el("button.categorie", { type: "button", "data-f": "", "data-cle": `cat-${c.cle}`, "data-aide": "Voir les jeux", "data-categorie": c.cle,
        "aria-pressed": String(c.cle === courante.cle), onclick: () => { rayon = c.cle; dessinerGrille(); const t = D.page.querySelector(".biblio-droite [data-f]"); if (t) focus2.poser(t); } },
      icone(c.ic), el("span", c.titre), el("small", String(c.jeux.length)))));
    D.biblioDroite = el("div.biblio-droite", ...contenuCategorie(courante));
    return [el("div.biblio",
      el("aside.biblio-gauche", el("h1", "Bibliothèque"), nav,
        el("button.puce.chercher", { type: "button", "data-f": "", "data-cle": "chercher", "data-aide": "Rechercher", onclick: recherche }, icone("loupe"), "Rechercher", picto("y"))),
      D.biblioDroite)];
  }

  function contenuCategorie(courante) {
    const grille = courante.jeux.length
      ? el("div.grille", { "data-groupe": "grille-biblio" }, ...courante.jeux.map((b) => tuileBiblio(b)))
      : el("section.vide", el("h2", courante.cle === "favoris" ? "Pas encore de favori" : "Rien ici"),
        el("p", courante.cle === "favoris" ? "Ouvre la fiche d'un jeu (X) et choisis « Ajouter aux favoris »." : "Aucun jeu dans cette catégorie."));
    return [el("div.entete-categorie", el("h2", courante.titre), el("small", `${courante.jeux.length} jeu${courante.jeux.length > 1 ? "x" : ""}`)), grille];
  }

  /** Redessiner seulement la grille de la bibliothèque (le focus reste à gauche). */
  function dessinerGrille() {
    if (onglet !== "bibliotheque" || !D.biblioDroite || !D.page.contains(D.biblioDroite)) return;
    const cats = categories();
    const courante = cats.find((c) => c.cle === rayon) || cats[0];
    D.page.querySelectorAll(".categorie").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.categorie === courante.cle)));
    D.biblioDroite.replaceChildren(...contenuCategorie(courante));
  }

  // ------------------------------------------------------------- Boutique
  // Une vraie vitrine : une bannière « À la une » qui tourne, puis des
  // rayons par envie, et le catalogue complet pour qui veut tout voir.
  const UNE = ["rocket-league", "steam-1086940", "steam-2379780", "steam-892970", "steam-1145360", "steam-1091500"];
  let uneIndice = 0;
  let uneMinuteur = null;

  function selectionUne() {
    return UNE.map((c) => vue.jeux.find((j) => j.cle === c)).filter((j) => j && j.etat !== "indisponible");
  }

  function banniere() {
    const liste = selectionUne();
    if (!liste.length) return null;
    uneIndice %= liste.length;
    const j = liste[uneIndice];
    const [genreEtat, etat] = ETATS[j.etat];
    const logo = el("img.une-logo", { src: `https://cdn.cloudflare.steamstatic.com/steam/apps/${j.steam}/logo.png`, alt: j.nom, draggable: "false" });
    const titre = el("h1.une-titre", { hidden: true }, j.nom);
    logo.addEventListener("error", () => { logo.remove(); titre.hidden = false; });
    const b = el("button.une.haut-de-page", { type: "button", "data-f": "", "data-cle": "une", "data-aide": "Voir",
      style: `--art:url("${art.heros(j.steam)}");--c1:${j.couleurs[0]};--c2:${j.couleurs[1]}`, onclick: () => ficheCatalogue(j) },
    el("div.une-texte",
      el("span.etiquette", "À la une"),
      logo, titre,
      el("div.badges", el(`span.badge${genreEtat ? "." + genreEtat : ""}`, etat), el("span.badge", j.genre)),
      el("p", j.note)),
    el("div.une-points", ...liste.map((_, i) => el(`i${i === uneIndice ? ".actif" : ""}`))),
    el("span.une-fleches", picto("gauche"), picto("droite")));
    b._fiche = () => ficheCatalogue(j);
    b._glisser = (sens) => { uneIndice = (uneIndice + sens + liste.length) % liste.length; remplacerBanniere(); };
    return b;
  }

  function remplacerBanniere() {
    const ancienne = D.page.querySelector(".une");
    if (!ancienne) return;
    const avaitFocus = focus2.actuel === ancienne;
    const nouvelle = banniere();
    ancienne.replaceWith(nouvelle);
    if (avaitFocus) focus2.poser(nouvelle, { defiler: false });
  }

  function pageBoutique() {
    const dispo = vue.jeux.filter((j) => j.etat !== "indisponible");
    const g = (re) => dispo.filter((j) => re.test(j.genre));
    const tri = (l) => l.slice().sort((a, b) => Number(a.installe) - Number(b.installe));
    return [
      banniere(),
      rangee("Gratuits pour commencer", tri(g(/Gratuit|Libre/)).map((j) => tuileCatalogue(j)), "r-gratuits", "rien à payer"),
      rangee("Les grands jeux, via Proton", tri(dispo.filter((j) => j.etat === "proton" && j.source === "steam")).slice(0, 24).map((j) => tuileCatalogue(j, "portrait")), "r-proton", "des jeux Windows qui tournent sous Linux"),
      rangee("Natifs Linux", tri(dispo.filter((j) => j.etat === "natif" && j.source === "steam")).map((j) => tuileCatalogue(j)), "r-natifs", "faits pour Linux"),
      rangee("Indés et petits bijoux", tri(g(/Indépendant|Occasionnel|Plateforme|Rythme/)).map((j) => tuileCatalogue(j, "portrait")), "r-indes"),
      rangee("Simulation et course", tri(g(/Simulation|Course/)).map((j) => tuileCatalogue(j)), "r-simu"),
      rangee("Stratégie et construction", tri(g(/Stratégie|Gestion|Bac à sable/)).map((j) => tuileCatalogue(j)), "r-strategie"),
      rangee("Rétro : les émulateurs", tri(g(/Émulation/)).map((j) => tuileCatalogue(j)), "r-retro", "tes anciennes consoles"),
      rangee("Jouer en nuage", dispo.filter((j) => j.etat === "nuage").map((j) => tuileCatalogue(j)), "r-nuage", "rien à installer"),
      rangee("Les plateformes de jeux", vue.plateformes.map(tuilePlateforme), "r-plateformes", "Steam, Heroic, Lutris…"),
      el("div.bas-boutique", { "data-groupe": "bas-boutique" },
        el("button.bouton", { type: "button", "data-f": "", "data-cle": "catalogue", "data-aide": "Tout voir", onclick: catalogueComplet }, icone("grille"), `Tout le catalogue · ${vue.jeux.length} jeux`),
        el("button.bouton", { type: "button", "data-f": "", "data-cle": "chercher-boutique", "data-aide": "Rechercher", onclick: recherche }, icone("loupe"), "Rechercher", picto("y"))),
    ];
  }

  function catalogueComplet() {
    let filtre = "tout";
    const FILTRES = [["tout", "Tout"], ["natif", "Natifs Linux"], ["proton", "Via Proton"], ["nuage", "En nuage"], ["indisponible", "Pas sur Linux"]];
    const n = el("div.couche.catalogue.defile", { role: "dialog", "aria-label": "Tout le catalogue" });
    const remplir = (cle) => {
      const jeux = vue.jeux.filter((j) => filtre === "tout" ? j.etat !== "indisponible" : j.etat === filtre).sort((a, b) => a.nom.localeCompare(b.nom, "fr"));
      n.replaceChildren(
        el("div.entete-page.haut-de-page", el("h1", "Tout le catalogue"),
          el("div.puces", { "data-groupe": "filtres-catalogue" }, ...FILTRES.map(([c, t]) => el("button.puce", { type: "button", "data-f": "", "data-cle": `fc-${c}`, "aria-pressed": String(filtre === c),
            onclick: () => { filtre = c; remplir(`fc-${c}`); } }, t)))),
        el("div.grille.paysage", { "data-groupe": "grille-catalogue" }, ...jeux.map((j) => tuileCatalogue(j))));
      const f = cle && n.querySelector(`[data-cle="${CSS.escape(cle)}"]`);
      if (f) focus2.poser(f, { defiler: false });
    };
    remplir();
    ouvrirCouche(n, { redessiner: () => remplir(focus2.actuel && focus2.actuel.dataset.cle) });
  }

  // ------------------------------------------------------------- Réglages
  // etat : inconnu, cherche, vu (cherché), encours, redemarrer. « console » :
  // la version qui l'attend ; « grenos » : la vue de linux/ui/src/maj.rs.
  const maj = { etat: "inconnu", version: null, console: null, connue: false, grenos: null, part: 0, texte: "", rate: "" };

  function ligneReglage({ cle, titre, texte, gauche, droite, faire, aide, coche }) {
    return el(`button.reglage${coche != null ? ".choix" : ""}`, { type: "button", "data-f": "", "data-cle": cle, "data-aide": aide || "Choisir", onclick: faire,
      "aria-pressed": coche != null ? String(coche) : null },
    coche != null ? el("span.radio", { "aria-checked": String(coche) }) : null, gauche || null,
    el("div.reglage-texte", el("b", titre), texte ? el("small", texte) : null), droite || null);
  }
  const interrupteur = (actif) => el("span.interrupteur", { "aria-checked": String(actif), role: "switch" }, el("i"));

  const pluriel = (n, un, plusieurs) => `${n} ${n > 1 ? plusieurs : un}`;
  /** Ce qui attend du côté de grenOS : paquets et applications. */
  const attendGrenos = () => (maj.grenos ? (maj.grenos.disponibles || 0) + (maj.grenos.flatpak || 0) : 0);

  function lignesMaj() {
    const g = maj.grenos || {};
    const n = attendGrenos();
    const cherche = maj.etat === "vu";
    const version = maj.version ? `Version ${maj.version}` : "Version installée";
    const texteGrenos = g.arme ? "Téléchargée : elle s'installe au prochain redémarrage."
      : n ? [g.disponibles ? pluriel(g.disponibles, "paquet", "paquets") : "", g.flatpak ? pluriel(g.flatpak, "application", "applications") : ""].filter(Boolean).join(" et ") + " à mettre à jour."
        : g.disponibles === 0 ? "À jour." : cherche ? "Ses dépôts n'ont pas répondu. Vérifie la connexion." : "Pas encore vérifié.";
    const texteConsole = maj.console ? `${version}. La version ${maj.console} est prête.`
      : cherche ? (maj.connue ? `${version} : c'est la dernière.` : `${version}. GitHub n'a pas répondu.`) : `${version}. Sa mise à jour est vérifiée en même temps.`;
    const aFaire = n || maj.console;
    const [titre, texte, aide, faire] =
      maj.etat === "encours" ? ["Mise à jour en cours…", `${(maj.texte || "Je prépare").replace(/[.…]$/, "")}. Tu peux continuer à jouer.`, "Patiente", null]
        : maj.etat === "cherche" ? ["Je cherche les mises à jour…", "Pour grenOS et pour la Console. Cela peut prendre quelques minutes.", "Patiente", null]
          : aFaire && !(g.arme && !maj.console) ? ["Tout mettre à jour", n && maj.console ? "grenOS et la Console. Le mot de passe peut être demandé." : n ? "grenOS. Le mot de passe peut être demandé." : "La Console. Le mot de passe peut être demandé.", "Mettre à jour", toutMettreAJour]
            : g.arme ? ["Redémarrer et installer", "La mise à jour de grenOS s'installe avant l'ouverture, puis le PC revient.", "Redémarrer", redemarrerMaj]
              : ["Chercher une mise à jour", "Pour grenOS et pour la Console.", "Chercher", chercherMaj];
    return [
      ligneReglage({ cle: "maj", titre, texte: maj.rate && faire ? `${maj.rate} ${texte}` : texte, aide, faire,
        droite: maj.etat === "encours" ? el("div.progression.petite", el("i", { style: `width:${Math.max(3, maj.part)}%` })) : icone("github") }),
      el("ul.liste-retrait.etat-maj",
        el("li", el("b", "grenOS"), ` : ${texteGrenos}`),
        el("li", el("b", "grenOS Console"), ` : ${texteConsole}`)),
      (g.nouveautes_a_venir || []).length ? el("div.nouveautes-maj", el("h3", "Ce que grenOS apporte"),
        el("ul.liste-retrait", ...g.nouveautes_a_venir.slice(0, 5).map((x) => el("li", x.titre)))) : null,
    ].filter(Boolean);
  }

  /** Aller à la page (le cadre passe par la première section, qui s'ouvrirait). */
  function voirMaj() { allerA("reglages"); section = "console"; dessinerReglages(); focus2.premier(D.reglagesDroite); }

  /** Redessiner la section sans prendre le cadre à qui est ailleurs. */
  function dessinerMaj() {
    if (couches.length) return;
    dessinerSection("console");
  }

  /** Redessiner une section si on la regarde. Le cadre reste sur sa ligne ; si
   *  elle est partie (application supprimée, réseau oublié), il va à sa voisine. */
  function dessinerSection(cle, cleFocus) {
    if (onglet !== "reglages" || section !== cle || !D.reglagesDroite) return;
    const n = focus2.actuel;
    const dedans = n && D.reglagesDroite.contains(n);
    const rang = dedans ? [...D.reglagesDroite.querySelectorAll("[data-f]")].indexOf(n) : 0;
    dessinerReglages(cleFocus || (dedans ? n.dataset.cle : null));
    if ((dedans || cleFocus) && !couches.length && !clavier.ouvert && !D.reglagesDroite.contains(focus2.actuel)) {
      const lignes = D.reglagesDroite.querySelectorAll("[data-f]");
      if (lignes.length) focus2.poser(lignes[Math.min(rang, lignes.length - 1)], { defiler: false });
    }
  }

  const parametres = window.creerParametres({
    ligne: ligneReglage, interrupteur, dialogue, panneau: choisirDans, redessiner: dessinerSection, toast,
    jeuOuvert: () => ouvert,
    // La bibliothèque et les tuiles des applications ne la montrent plus.
    applicationRetiree: () => { chargerApplications().then(rafraichir).catch(() => {}); },
  });

  async function lireMaj(chercher) {
    const e = await pont.appeler("console_maj_etat", { chercher });
    maj.version = e.version;
    maj.grenos = e.grenos;
    if (chercher) { maj.console = e.console; maj.connue = e.console_connue; }
  }

  async function chercherMaj() {
    maj.etat = "cherche"; maj.rate = ""; dessinerMaj();
    try { await lireMaj(true); maj.etat = "vu"; }
    catch (e) { maj.etat = "inconnu"; toast(String(e.message || e)); }
    dessinerMaj();
  }

  async function toutMettreAJour() {
    maj.etat = "encours"; maj.part = 0; maj.texte = ""; maj.rate = ""; dessinerMaj();
    try { const r = await pont.appeler("console_maj_tout", {}); if (r && r.geste) toast("Mise à jour…", r.geste); }
    catch (e) { maj.etat = "vu"; toast(String(e.message || e)); dessinerMaj(); }
  }
  pont.ecouter("maj-tout-avance", (a) => { maj.part = a.part; maj.texte = a.texte; dessinerMaj(); });
  pont.ecouter("maj-tout-fin", async (b) => {
    if (b.console) { maj.version = b.version; maj.console = null; maj.connue = true; }
    else if (b.console === false) maj.console = b.version;
    const faite = maj.version;
    maj.rate = b.grenos ? "" : b.texte;
    if (b.console === false) maj.rate = `${maj.rate} La Console n'a pas pu être mise à jour.`.trim();
    await lireMaj(false).catch(() => {});
    // La Console ouverte est encore l'ancienne : elle ne se dit pas à jour
    // d'après elle-même.
    if (b.console) maj.version = faite;
    maj.etat = "vu";
    dessinerMaj();
    toast(maj.rate || (maj.grenos && maj.grenos.arme ? "Mise à jour prête : redémarre pour l'installer."
      : b.console ? `La Console ${faite} est installée : elle s'ouvrira au prochain démarrage.` : b.texte));
  });

  async function redemarrerMaj() {
    const choix = await dialogue({ titre: "Redémarrer et installer ?", texte: ouvert ? `${ouvert.nom} est encore ouvert : ce qui n'est pas sauvegardé sera perdu.` : "La mise à jour s'installe, puis le PC revient. N'éteins pas pendant ce temps.",
      boutons: [["annuler", "Plus tard", "principal"], ["redemarrer", "Redémarrer", ouvert ? "danger" : ""]] });
    if (choix !== "redemarrer") return;
    try { const r = await pont.appeler("maj_redemarrer", {}); toast(pont.SIMULE ? "Simulé : le PC redémarrerait." : "Le PC redémarre…", r && r.geste); }
    catch (e) { toast(String(e.message || e)); }
  }

  /** Sans le bureau, personne d'autre ne le dirait : une fois par séance. */
  let majDite = false;
  async function guetterMaj() {
    if (majDite || document.hidden || maj.etat !== "inconnu") return;
    await lireMaj(false).catch(() => {});
    if (!attendGrenos() && !(maj.grenos && maj.grenos.arme)) return;
    majDite = true;
    toast("Une mise à jour de grenOS est prête : bouton Xbox, puis « Mettre à jour ».");
  }

  async function choisirDemarrage(choix) {
    try {
      const r = await pont.appeler("console_demarrage", { choix });
      demarrage = r.choix;
      toast(choix === "console" ? "Au prochain démarrage, le PC ouvre grenOS Console." : "Au prochain démarrage, le PC ouvre le bureau grenOS.", r.geste);
    } catch (e) { toast(String(e.message || e)); }
    dessinerReglages(choix === "console" ? "dem-console" : "dem-grenos");
  }

  const SECTIONS = [
    ["manette", "Manette", "manette"],
    ...parametres.SECTIONS,
    ["confort", "Lisibilité et confort", "oeil"],
    ["demarrage", "Démarrage et bureau", "bureau"],
    ["amis", "Amis et comptes", "amis"],
    ["steam", "Steam Big Picture", "ecran"],
    ["console", "Mises à jour", "github"],
    ["aide", "Aide", "info"],
  ];

  function contenuSection() {
    const lignes = parametres.contenu(section);
    if (lignes) return lignes;
    if (section === "manette") {
      const m = entree.manettes.map((g) => reveil.decrire(g));
      const premiere = m.find((d) => d.possible) || m[0];
      const actif = reveil.actif;
      return [
        el("h2", "Manette"),
        el("div.carte-manettes", m.length
          ? m.map((d) => el("div.manette-vue", icone("manette"), el("div", el("b", d.nom), el("small", d.usb ? `USB ${d.cle} · prête` : "Prête"))))
          : el("p.indice", "Aucune manette vue : appuie sur une touche de la manette.")),
        ligneReglage({ cle: "reveil", titre: "Réveil par la manette",
          texte: actif ? "Activé : en veille, une touche de la manette réveille le PC. Il s'allume toujours au bouton du boîtier." : "Désactivé : seul le bouton du boîtier réveille le PC.",
          droite: interrupteur(actif), aide: actif ? "Désactiver" : "Activer",
          faire: async () => {
            if (!actif && premiere && !premiere.possible) toast("Cette manette est en Bluetooth : branche-la en USB, ou passe par l'adaptateur Xbox, pour qu'elle réveille le PC.");
            try {
              const r = await reveil.changer(!actif, premiere && premiere.usb);
              toast(actif ? "Réveil par la manette désactivé." : "Réveil par la manette activé.", r && r.geste);
            } catch (e) { toast(String(e.message || e)); }
            dessinerReglages("reveil");
          } }),
        ligneReglage({ cle: "reveil-comment", titre: "Comment marche le réveil", texte: "Ce que grenOS règle, et ce qui dépend du BIOS.", droite: icone("info"), aide: "Lire", faire: () => ficheReveil(premiere) }),
        ligneReglage({ cle: "vibrer", titre: "Tester la vibration", texte: m.length ? "La manette vibre une fois." : "Branche une manette d'abord.", droite: icone("eclair"), aide: "Vibrer",
          faire: () => { entree.vibrer(300, 0.8); toast(m.length ? "Bzzz." : "Aucune manette vue."); } }),
      ];
    }
    if (section === "confort") {
      const choix = (cle, titre, options) => el("div.choix-ligne", { role: "radiogroup", "aria-label": titre }, el("b", titre),
        el("div.puces", { "data-groupe": `confort-${cle}` }, ...options.map(([v, t]) => el("button.puce", { type: "button", role: "radio", "data-f": "", "data-cle": `cf-${cle}-${v}`, "data-aide": "Choisir",
          "aria-checked": String(CONFORT[cle] === v), "aria-pressed": String(CONFORT[cle] === v), onclick: () => reglerConfort(cle, v, `cf-${cle}-${v}`) },
        cle === "cadre" ? el("i.pastille-cadre", { "data-couleur": v }) : null, t))));
      const bascule = (cle, titre, texte) => ligneReglage({ cle: `cf-${cle}`, titre, texte, droite: interrupteur(CONFORT[cle]), aide: CONFORT[cle] ? "Désactiver" : "Activer",
        faire: () => { reglerConfort(cle, !CONFORT[cle], `cf-${cle}`); if (cle === "vibrations") entree.vibrer(120, 0.5); } });
      return [
        el("h2", "Lisibilité et confort"),
        el("p.chapeau", "Pour mieux voir de loin, et mieux viser. Le changement se voit tout de suite."),
        choix("taille", "Taille du texte et des tuiles", [["normale", "Normale"], ["grande", "Grande"], ["geante", "Très grande"]]),
        choix("cadre", "Couleur du cadre lumineux", [["bleu", "Bleu"], ["jaune", "Jaune"], ["vert", "Vert"], ["rose", "Rose"]]),
        bascule("contraste", "Contraste élevé", "Fond noir, textes blancs, bords plus nets."),
        bascule("animations", "Animations", "Les glissements et les ondes. Coupées : tout change d'un coup."),
        bascule("vibrations", "Vibrations", "La manette vibre un peu à chaque appui."),
        choix("rond", "Taille du petit rond", [[80, "Petit"], [100, "Normal"], [130, "Grand"], [165, "Très grand"]]),
        choix("souris", "Vitesse du petit rond", [[60, "Lente"], [100, "Normale"], [130, "Rapide"], [160, "Très rapide"]]),
      ];
    }
    if (section === "steam") {
      const lien = (cle, l, titre, texte, ic) => ligneReglage({ cle, titre, texte, droite: icone(ic), aide: "Ouvrir", faire: () => steam(l) });
      return [
        el("h2", "Steam Big Picture"),
        el("p.chapeau", "Les écrans de Steam faits pour la manette. Le bouton Xbox te ramène ici."),
        lien("st-bp", "bigpicture", "Ouvrir Big Picture", "Toute l'interface télé de Steam : succès, captures, réglages de manette.", "ecran"),
        lien("st-dl", "telechargements", "Téléchargements", "Ce que Steam installe et met à jour en ce moment.", "paquet"),
        lien("st-amis", "amis", "Amis et discussions Steam", "Écrire à un ami, le rejoindre dans son jeu.", "amis"),
      ];
    }
    if (section === "demarrage") {
      return [
        el("h2", "Démarrage et bureau"),
        el("p.chapeau", "Ce que le PC ouvre quand tu l'allumes. Le même choix est dans Paramètres de grenOS."),
        ligneReglage({ cle: "dem-grenos", titre: "Le bureau grenOS", texte: "Comme d'habitude : tes applications, la barre des tâches. La Console s'ouvre quand tu veux.", coche: demarrage !== "console", aide: "Choisir", faire: () => choisirDemarrage("grenos") }),
        ligneReglage({ cle: "dem-console", titre: "grenOS Console", texte: "Directement tes jeux, comme une console : le mot de passe se tape à la manette, et le bureau ne s'ouvre que si tu choisis « Revenir sur grenOS ».", coche: demarrage === "console", aide: "Choisir", faire: () => choisirDemarrage("console") }),
        el("div.separateur"),
        ligneReglage({ cle: "steam-pret", titre: "Préparer Steam d'avance", texte: "Steam s'ouvre sans fenêtre en même temps que la Console : tes jeux démarrent plus vite, et tu es en ligne pour tes amis.", droite: interrupteur(CONFORT.steamPret), aide: CONFORT.steamPret ? "Désactiver" : "Activer",
          faire: () => { reglerConfort("steamPret", !CONFORT.steamPret, "steam-pret"); if (CONFORT.steamPret) pont.appeler("console_steam_pret", {}).catch(() => {}); } }),
        ligneReglage({ cle: "bureau-maintenant", titre: "Revenir sur grenOS maintenant", texte: "La Console reste ouverte : le bouton Xbox te ramène ici.", droite: icone("bureau"), aide: "Aller au bureau", faire: bureau }),
        parametres.fenetre("tous-reglages", "Tous les réglages de grenOS", "Heure, compte, partitions, matériel… La fenêtre Paramètres du bureau, avec le petit rond.", "tout"),
        ligneReglage({ cle: "veille", titre: "Mettre en veille", texte: reveil.actif ? "Une touche de la manette réveillera le PC." : "Le bouton du boîtier réveillera le PC.", droite: icone("lune"), aide: "Mettre en veille", faire: veille }),
      ];
    }
    if (section === "amis") {
      return [
        el("h2", "Amis et comptes"),
        el("p.chapeau", "Tes amis viennent du compte connecté dans Steam sur ce PC. Rien à taper, aucune clé."),
        ...(amis ? amis.comptes : []).map((c) => ligneReglage({ cle: `compte-${c.plateforme}`, titre: c.plateforme === "steam" ? "Steam" : "Epic Games",
          texte: c.message || (c.connecte ? `Connecté${amis.moi && c.plateforme === "steam" ? ` : ${amis.moi.pseudo}` : ""}. ${pluriel(amis.amis.length, "ami", "amis")}, ${presents().length} en ligne.` : "Pas connecté."),
          droite: el(`span.badge${c.connecte ? ".ok" : ""}`, c.connecte ? "Connecté" : "À connecter"), aide: c.connecte ? "Ouvrir" : "Se connecter",
          faire: c.plateforme === "steam" && !c.connecte ? connecterSteam : () => ouvrirPlateforme(c.plateforme, `${c.plateforme === "steam" ? "Steam" : "Le lanceur Epic"} s'ouvre.`) })),
        steamConnecte() ? ligneReglage({ cle: "ajouter-ami", titre: "Ajouter un ami", texte: amis.moi ? `Avec son code ami. Le tien, à donner : ${codeLisible(amis.moi.code)}` : "Avec son code ami.", droite: icone("plus"), aide: "Écrire le code", faire: ajouterAmi }) : null,
        ligneReglage({ cle: "compte-discord", titre: "Discord", texte: compteDiscord.connecte ? `Connecté${compteDiscord.pseudo ? ` : ${compteDiscord.pseudo}` : ""}.` : "Relie ton compte pour choisir ton serveur dans une liste. Discord s'ouvre dans ton navigateur : la Console ne voit pas ton mot de passe.",
          gauche: compteDiscord.avatar ? el("img.avatar-discord", { src: compteDiscord.avatar, alt: "" }) : null,
          droite: el(`span.badge${compteDiscord.connecte ? ".ok" : ""}`, compteDiscord.connecte ? "Connecté" : "À connecter"), aide: compteDiscord.connecte ? "Déconnecter" : "Se connecter", faire: compteDiscord.connecte ? delierDiscord : relierDiscord }),
        ligneReglage({ cle: "discord", titre: "Mon serveur Discord", texte: discord && discord.nom ? `${discord.nom} : ${discord.en_ligne} en ligne. Affiché dans le volet du bouton Xbox.` : serveurDiscord() ? `${serveurDiscord().nom}. Affiché dans le volet du bouton Xbox.` : compteDiscord.serveurs.length ? "Choisis celui à montrer dans le volet du bouton Xbox." : "Son identifiant (clic droit sur le serveur → Copier l'identifiant), ou relie ton compte juste au-dessus.", droite: icone("amis"), aide: "Choisir", faire: choisirServeur }),
        ligneReglage({ cle: "voir-amis", titre: "Voir mes amis", texte: "Aussi avec le bouton Vue (deux carrés) de la manette, partout. X sur un ami pour lui écrire.", droite: icone("amis"), aide: "Voir", faire: () => panneauAmis() }),
      ].filter(Boolean);
    }
    if (section === "console") {
      return [
        el("h2", "Mises à jour"),
        ...lignesMaj(),
        el("div.separateur"),
        ligneReglage({ cle: "desinstaller", titre: "Désinstaller le mode jeu", texte: "Tout part, le PC redevient comme avant. Aussi dans Paramètres de grenOS.", droite: icone("paquet"), aide: "Voir", faire: ficheDesinstaller }),
      ];
    }
    return [
      el("h2", "Aide"),
      ligneReglage({ cle: "tuto", titre: "Revoir le guide de départ", texte: "Les boutons de la manette, en une minute.", droite: icone("info"), aide: "Ouvrir", faire: () => tutoriel(true) }),
      ligneReglage({ cle: "gestes", titre: "Tous les boutons", texte: "A choisir · B retour · X détails · Y rechercher · LB/RB onglets · Vue amis · Xbox menu, éteindre, et retour depuis un jeu", droite: icone("manette"), aide: "Voir", faire: () => tutoriel(true, 1) }),
    ];
  }

  async function relierDiscord() {
    try {
      compteDiscord = await pont.appeler("console_discord_relier", {});
      toast(compteDiscord.pseudo ? `Discord est relié : ${compteDiscord.pseudo}.` : "Discord est relié.");
    } catch (e) { const t = String(e.message || e); if (t && t !== "Error") toast(t); }
    if (onglet === "reglages" && !couches.length) dessinerReglages(compteDiscord.connecte ? "discord" : "compte-discord");
  }

  async function delierDiscord() {
    const choix = await dialogue({ titre: "Déconnecter Discord ?", texte: "La Console oublie ton compte, et Discord annule son accès. Le serveur choisi reste.", boutons: [["annuler", "Annuler", "principal"], ["delier", "Déconnecter", "danger"]] });
    if (choix !== "delier") return;
    try { await pont.appeler("console_discord_delier", {}); toast("Discord est déconnecté."); } catch (e) { toast(String(e.message || e)); }
    await chargerCompteDiscord();
    dessinerReglages("compte-discord");
  }

  async function choisirServeur() {
    if (!compteDiscord.serveurs.length) { saisirDiscord(); return; }
    const id = await choisirDans({ titre: "Mon serveur Discord", texte: "Celui du volet, pendant un jeu",
      options: [...compteDiscord.serveurs.map((s) => ({ cle: s.id, titre: s.nom, texte: `${s.en_ligne} en ligne`, coche: !!discord && discord.serveur === s.id })), { cle: "autre", titre: "Un autre serveur", texte: "Taper son identifiant" }] });
    if (id === "autre") { saisirDiscord(); return; }
    if (!id) return;
    try {
      await pont.appeler("console_discord_serveur", { id });
      await chargerDiscord();
      toast(`${serveurDiscord() ? serveurDiscord().nom : "Le serveur"} : dans le volet du bouton Xbox.`);
    } catch (e) { toast(String(e.message || e)); }
    dessinerReglages("discord");
  }

  function saisirDiscord() {
    clavier.ouvrir({
      titre: "Serveur Discord", indice: "17 à 20 chiffres", max: 20,
      surValider: async (v) => {
        try {
          await pont.appeler("console_discord_serveur", { id: v });
          await chargerDiscord();
          toast(discord && discord.nom ? `Discord : ${discord.nom}.` : ((discord && discord.message) || "Serveur gardé."));
        } catch (e) { toast(String(e.message || e)); }
        dessinerReglages("discord");
      },
      surFermer: () => dessinerReglages("discord"),
    });
  }

  function pageReglages() {
    D.reglagesDroite = el("div.reglages-droite", { "data-groupe": "reglages-droite", "data-colonne": "" }, ...contenuSection());
    return [el("div.reglages",
      el("aside.reglages-gauche", el("h1", "Réglages"),
        el("nav", { "data-groupe": "sections", "data-colonne": "", "data-entree": "actif" }, ...SECTIONS.map(([cle, titre, ic]) => el("button.section-reglage", {
          type: "button", "data-f": "", "data-cle": `sec-${cle}`, "data-section": cle, "data-aide": "Ouvrir", "aria-pressed": String(section === cle),
          onclick: () => { section = cle; parametres.entrer(cle); dessinerReglages(); focus2.premier(D.reglagesDroite); } }, icone(ic), el("span", titre))))),
      D.reglagesDroite)];
  }

  /** Redessiner seulement la partie droite des réglages (le focus reste). */
  function dessinerReglages(cleFocus) {
    if (onglet !== "reglages" || !D.reglagesDroite || !D.page.contains(D.reglagesDroite)) return;
    D.page.querySelectorAll(".section-reglage").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.section === section)));
    D.reglagesDroite.replaceChildren(...contenuSection());
    const n = cleFocus && D.reglagesDroite.querySelector(`[data-cle="${CSS.escape(cleFocus)}"]`);
    if (n && !couches.length) focus2.poser(n, { defiler: false });
    majAide();
  }

  // ------------------------------------------------------------ dessiner
  function dessiner(cleFocus) {
    if (!vue) return;
    D.onglets.querySelectorAll(".onglet").forEach((o) => o.setAttribute("aria-selected", String(o.dataset.onglet === onglet)));
    document.body.dataset.onglet = onglet;
    const cle = cleFocus || (focus2.actuel && D.page.contains(focus2.actuel) ? focus2.actuel.dataset.cle : null);
    const contenu = { accueil: pageAccueil, bibliotheque: pageBibliotheque, boutique: pageBoutique, reglages: pageReglages }[onglet]();
    // Une rangée redessinée reste où on l'avait fait glisser.
    const glissees = [...D.page.querySelectorAll("[data-groupe] > .piste")].filter((x) => x._x).map((x) => [x.parentElement.dataset.groupe, x._x]);
    D.page.replaceChildren(...contenu.filter(Boolean));
    for (const [groupe, x] of glissees) { const piste = D.page.querySelector(`[data-groupe="${groupe}"] > .piste`); if (piste) poserPiste(piste, x); }
    if (!couches.length) {
      const n = cle && D.page.querySelector(`[data-cle="${CSS.escape(cle)}"]`);
      if (n) focus2.poser(n);
      else focus2.premier(D.page);
    }
    majAide();
    majBarre();
    clearInterval(uneMinuteur);
    if (onglet === "boutique") {
      uneMinuteur = setInterval(() => {
        const b = D.page.querySelector(".une");
        if (b && focus2.actuel !== b && !couches.length && !document.hidden) b._glisser(1);
      }, 7000);
    }
  }

  function redessinerEnPlace() {
    const haut = couches[couches.length - 1];
    if (haut && haut.redessiner) haut.redessiner();
    else if (!couches.length) dessiner();
  }

  function allerA(cle) {
    while (couches.length) fermerCouche(couches[couches.length - 1].noeud);
    if (onglet === cle) { D.page.scrollTo({ top: 0 }); focus2.premier(D.page); return; }
    onglet = cle;
    D.page.scrollTop = 0;
    dessiner(null);
    focus2.premier(D.page);
  }

  // ------------------------------------------------------------- couches
  function ouvrirCouche(noeud, { focus = true, surFermer, redessiner } = {}) {
    const c = { noeud, retour: focus2.actuel, retourCle: focus2.actuel && focus2.actuel.dataset.cle, surFermer, redessiner };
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
      const dessous = couches.length ? couches[couches.length - 1].noeud : D.page;
      let retour = c.retour && document.body.contains(c.retour) && !c.retour.closest("[hidden]") ? c.retour : null;
      if (!retour && c.retourCle) retour = dessous.querySelector(`[data-cle="${CSS.escape(c.retourCle)}"]`);
      if (retour) focus2.poser(retour, { defiler: false });
      else focus2.premier(dessous);
    }
    if (perimee && !couches.length) { perimee = false; dessiner(); }
    majAide();
  }

  /** Une question, des boutons ; rend la clé du bouton choisi (B : « annuler »). */
  function dialogue({ titre, texte, boutons, delai, image }) {
    return new Promise((ok) => {
      let n = null, minuteur = null;
      const finir = (cle) => { clearInterval(minuteur); fermerCouche(n); ok(cle); };
      // Un compte à rebours : sans réponse, `delai.cle` est choisi.
      const compte = delai ? el("p.dialogue-compte", delai.texte(delai.secondes)) : null;
      if (delai) {
        const fin = Date.now() + delai.secondes * 1000;
        minuteur = setInterval(() => {
          const reste = Math.ceil((fin - Date.now()) / 1000);
          if (reste <= 0) finir(delai.cle); else compte.textContent = delai.texte(reste);
        }, 250);
      }
      n = el("div.couche.dialogue", { role: "alertdialog", "aria-label": titre },
        el("div.dialogue-boite", image || null, el("h2", titre), texte ? el("p", texte) : null, compte,
          el("div.dialogue-boutons", { "data-groupe": "dialogue" }, ...boutons.map(([cle, t, genre]) =>
            el(`button.bouton${genre ? "." + genre : ""}`, { type: "button", "data-f": "", "data-cle": `d-${cle}`, "data-aide": "Choisir", onclick: () => finir(cle) }, t)))));
      const c = ouvrirCouche(n);
      c.annuler = () => finir("annuler");
    });
  }

  /** Une liste dans le panneau de droite ; rend la clé choisie, ou null (B). */
  function choisirDans({ titre, texte, options }) {
    return new Promise((ok) => {
      let choisi = null;
      const n = el("div.couche.panneau-arriere", { role: "dialog", "aria-label": titre },
        el("div.panneau-lateral.defile", el("div.panneau-tete", el("h2", titre), texte ? el("small", texte) : null),
          el("div.panneau-choix", ...options.map((o) => ligneReglage({ cle: `ch-${o.cle}`, titre: o.titre, texte: o.texte, coche: !!o.coche, aide: "Choisir", faire: () => { choisi = o.cle; fermerCouche(n); } })))));
      n.addEventListener("click", (e) => { if (e.target === n) fermerCouche(n); });
      ouvrirCouche(n, { surFermer: () => ok(choisi) });
      const actuel = n.querySelector('.reglage[aria-pressed="true"]');
      if (actuel) focus2.poser(actuel);
    });
  }

  // -------------------------------------------------------------- fiches
  function boutonAction(act, cle = "action") {
    if (act.progres) {
      return el("div.action-progres", { "data-f": "", "data-cle": cle, tabindex: "0", "data-aide": "Patiente" },
        el("div.progression", el("i", { style: `width:${Math.max(3, act.progres.part)}%` })), el("small", act.progres.texte));
    }
    return el(`button.bouton${cle === "action" ? ".principal" : ""}`, { type: "button", "data-f": "", "data-cle": cle, disabled: act.inactif || null,
      "data-aide": act.texte, onclick: () => act.faire && act.faire() }, icone(act.icone), act.texte);
  }

  function fiche({ nom, couleurs, image, appid, etiquettes, texte, actions, details, infosJeu }) {
    const n = el("div.couche.fiche", { role: "dialog", "aria-label": nom, style: appid ? `--art:url("${art.heros(appid)}")` : "" },
      el("div.fiche-fond", { style: `--c1:${couleurs[0]};--c2:${couleurs[1]}` }),
      el("div.fiche-corps",
        el("div.fiche-jaquette", image),
        el("div.fiche-texte",
          el("div.badges", ...etiquettes.filter(Boolean).map(([genre, t]) => el(`span.badge${genre ? "." + genre : ""}`, t))),
          el("h1", nom),
          texte ? el("p.fiche-note", texte) : null,
          infosJeu ? el("dl.fiche-infos", ...infosJeu.filter(Boolean).flatMap(([t, v]) => [el("div", el("dt", t), el("dd", v))])) : null,
          details || null,
          el("div.fiche-actions", { "data-groupe": "fiche-actions" }, ...actions,
            el("button.bouton", { type: "button", "data-f": "", "data-cle": "retour", "data-aide": "Retour", onclick: () => fermerCouche(n) }, picto("b"), "Retour")))));
    return n;
  }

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
    return c;
  }

  // La page sous la fiche suit aussi (une tuile passe à « Installé »).
  function dessinerDessous() {
    D.page.replaceChildren(...{ accueil: pageAccueil, bibliotheque: pageBibliotheque, boutique: pageBoutique, reglages: pageReglages }[onglet]().filter(Boolean));
  }

  function ficheCatalogue(j0) {
    ouvrirFiche(() => {
      const j = vue.jeux.find((x) => x.cle === j0.cle) || j0;
      const [genre, etat, explication] = ETATS[j.etat];
      const act = actionCatalogue(j);
      const a = { couverture: j.steam ? art.portrait(j.steam) : null, logo: j.logo || (j.source === "flatpak" ? art.icone(j.identifiant) : null) };
      return fiche({
        nom: j.nom, couleurs: j.couleurs, appid: j.steam, image: jaquette(j.nom, j.couleurs, a),
        etiquettes: [[genre, etat], j.installe ? ["ok", "Installé"] : null, /Gratuit|Libre/.test(j.genre) ? ["ok", "Gratuit"] : null],
        texte: j.note, actions: [boutonAction(act), j.steam && vue.steam ? boutonAction({ texte: "Voir sur Steam", icone: "ecran", faire: () => steam(`boutique:${j.steam}`) }, "boutique-steam") : null].filter(Boolean),
        infosJeu: [["Genre", j.genre], ["Sous Linux", explication], ["Installation", SOURCES[j.source] || ""]],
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
      const estOuvert = memeJeu(ouvert, b.origine, b.id);
      const act = estOuvert
        ? { texte: "Reprendre", icone: "jouer", faire: reprendre }
        : installeMaintenant ? { texte: "Jouer", icone: "jouer", faire: () => jouer("steam", b.id, b.nom) }
          : enCompte ? { texte: "Installer avec Steam", icone: "paquet", faire: () => steamInstaller(b.id, b.nom) }
            : { texte: "Jouer", icone: "jouer", faire: () => jouer(b.origine, b.id, b.nom, appidDe(b)) };
      const actions = [boutonAction(act)];
      if (estOuvert) actions.push(boutonAction({ texte: `Fermer ${b.nom}`, icone: "croix", faire: () => fermerJeu() }, "fermer-jeu"));
      if (b.origine === "steam" || enCompte) actions.push(boutonAction({ texte: "Page Steam", icone: "ecran", faire: () => steam(`jeu:${b.id}`) }, "page-steam"));
      if (!enCompte) {
        const fav = favoris.has(`${b.origine}|${b.id}`);
        actions.push(boutonAction({ texte: fav ? "Retirer des favoris" : "Ajouter aux favoris", icone: "etoile", faire: () => {
          const oui = basculerFavori(b);
          toast(oui ? `${b.nom} est dans tes favoris.` : `${b.nom} n'est plus dans tes favoris.`);
          redessinerEnPlace();
        } }, "favori"));
      }
      const etiquettes = [["", ORIGINES[installeMaintenant ? "steam" : b.origine]], estOuvert ? ["ok", "En cours"] : null];
      if (cat) etiquettes.push([ETATS[cat.etat][0], ETATS[cat.etat][1]]);
      const infosJeu = [cat ? ["Genre", cat.genre] : null, b.taille_go > 0.05 ? ["Sur le disque", `${b.taille_go.toFixed(1).replace(".", ",")} Go`] : null,
        ["Dernière partie", derniers.includes(`${b.origine}|${b.id}`) ? "récemment" : "jamais lancé ici"]];
      return fiche({
        nom: b.nom, couleurs, appid: appidDe(b), image: jaquette(b.nom, couleurs, artBiblio(b)),
        etiquettes, texte: cat ? cat.note : null, actions, infosJeu,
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
        el("li", "le choix « démarrer sur la Console », s'il est fait : le PC redémarre sur le bureau ;"),
        el("li", "ce que la Console a gardé dans ton dossier personnel (derniers jeux, favoris…)."),
        el("li.note", "Rien d'autre ne démarrait tout seul : il n'y a ni service ni tâche de fond à arrêter.")),
      actions: [boutonAction({ texte: "Désinstaller", icone: "eteindre", faire: async () => {
        const r = await pont.appeler("console_desinstaller", {}).catch((e) => { toast(String(e.message || e)); return null; });
        fermerCouche(n);
        if (r) toast(pont.SIMULE ? "Simulé : grenOS Console serait désinstallé." : "grenOS Console est désinstallé.", r.geste);
      } })],
    })));
  }

  // ------------------------------------------------------------ recherche
  const sansAccents = (s) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

  function recherche() {
    let texte = "";
    const champ = el("button.champ-recherche", { type: "button", "data-f": "", "data-cle": "champ", "data-aide": "Écrire", onclick: () => saisir() });
    const resultats = el("div.resultats.defile");
    const n = el("div.couche.recherche", { role: "dialog", "aria-label": "Rechercher" },
      el("div.recherche-tete", icone("loupe"), champ), resultats);

    function remplir() {
      const q = sansAccents(texte.trim());
      champ.replaceChildren(texte ? el("span", texte) : el("span.indice", "Un jeu, une plateforme, un ami…"));
      if (!q) { resultats.replaceChildren(el("p.indice-grand", "Tape le nom d'un jeu.")); return; }
      const ok = (s) => sansAccents(s).includes(q);
      const blocs = [
        rangee("Dans ta bibliothèque", vue.bibliotheque.filter((b) => ok(b.nom)).map((b) => tuileBiblio(b)), "r-biblio"),
        rangee("Dans ton compte Steam", vue.compte.filter((b) => ok(b.nom)).map((b) => tuileBiblio(b)), "r-compte"),
        rangee("Boutique", vue.jeux.filter((j) => ok(j.nom) && !j.installe).slice(0, 24).map((j) => tuileCatalogue(j)), "r-jeux"),
        rangee("Plateformes", vue.plateformes.filter((p) => ok(p.nom)).map(tuilePlateforme), "r-plateformes"),
        amis ? rangee("Amis", amis.amis.filter((a) => ok(a.pseudo)).map((a) => bulleAmi(a, `ra-${a.id}`)), "r-amis") : null,
      ].filter(Boolean);
      resultats.replaceChildren(...(blocs.length ? blocs : [el("p.indice-grand", `Rien pour « ${texte.trim()} ».`)]));
    }

    function saisir() {
      clavier.ouvrir({
        titre: "Rechercher", valeur: texte, indice: "Un jeu, une plateforme, un ami…",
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

  // --------------------------------------------------------- applications
  // Spotify, YouTube, Discord… s'ouvrent par-dessus le jeu, sans le fermer.
  // La manette y devient une souris (un petit rond), et un clavier s'ouvre
  // quand on clique dans un champ de texte.
  const COULEURS_APPLIS = { spotify: ["#062812", "#1db954"], youtube: ["#3b0006", "#e11d2e"], discord: ["#1b1f4b", "#5865f2"], twitch: ["#26105c", "#9146ff"],
    netflix: ["#1a0203", "#b20710"], primevideo: ["#04182b", "#0f79af"], deezer: ["#1b0833", "#a238ff"] };
  let applications = [];
  let navigateurs = null; // { choisi, liste }

  async function chargerApplications() {
    const [a, n] = await Promise.all([pont.appeler("console_applications", {}).catch(() => null), pont.appeler("console_navigateurs", {}).catch(() => null)]);
    if (a) applications = a;
    if (n) navigateurs = n;
  }

  async function ouvrirApplication(a) {
    try {
      await pont.appeler("console_application", { cle: a.cle });
      if (pont.SIMULE) navigateurSimule(a.nom);
    } catch (e) { toast(String(e.message || e)); }
  }

  function tuileApplication(a) {
    const couleurs = COULEURS_APPLIS[a.cle] || couleursDe(a.nom);
    const p = a.flatpak && enCours.get(a.flatpak);
    return tuile({ cle: `appli-${a.cle}`, nom: a.nom, sous: a.ouverte ? "Ouverte" : a.web ? "Sur le web" : "Installée", couleurs, forme: "carre", aide: a.ouverte ? "Revenir" : "Ouvrir",
      badge: a.ouverte ? "Ouverte" : null, progres: p, fiche: () => ficheApplication(a.cle), faire: () => ouvrirApplication(a),
      face: el("div.jaquette.face-appli", { style: `--c1:${couleurs[0]};--c2:${couleurs[1]}` }, el("span.lettre-appli", { "aria-hidden": "true" }, a.nom.slice(0, 1)), el("span.titre-jaquette", a.nom)) });
  }

  function ficheApplication(cle) {
    ouvrirFiche(() => {
      const a = applications.find((x) => x.cle === cle);
      const couleurs = COULEURS_APPLIS[a.cle] || couleursDe(a.nom);
      const actions = [boutonAction({ texte: a.ouverte ? "Revenir dessus" : "Ouvrir", icone: "jouer", faire: () => ouvrirApplication(a) })];
      if (a.flatpak) actions.push(boutonAction({ texte: "Installer l'application", icone: "paquet", progres: enCours.get(a.flatpak), faire: () => installerFlatpak(a.flatpak, a.nom) }, "installer-appli"));
      return fiche({ nom: a.nom, couleurs, image: el("div.jaquette.face-appli", { style: `--c1:${couleurs[0]};--c2:${couleurs[1]}` }, el("span.lettre-appli", a.nom.slice(0, 1))),
        etiquettes: [["", "Application"], a.web ? ["", "Sur le web"] : ["ok", "Installée"], a.ouverte ? ["ok", "Ouverte"] : null],
        texte: "Elle s'ouvre par-dessus ton jeu, sans le fermer : écoute, discute, puis reviens avec le bouton Xbox.", actions });
    });
  }

  function rangeeApplications() {
    return rangee("Applications", [tuileNavigateur(), ...applications.map(tuileApplication)], "applications", "même pendant un jeu");
  }

  async function steam(lien) {
    try {
      await pont.appeler("console_steam", { lien });
      toast("Steam s'ouvre. Le bouton Xbox te ramène ici.");
    } catch (e) { toast(String(e.message || e)); }
  }

  // ------------------------------------------------------------ navigateur
  // Des favoris, une adresse (ou une recherche) au clavier virtuel, les
  // derniers sites, et le navigateur de son choix : ceux du PC (Opera,
  // Chrome, Firefox…), ceux qu'on peut installer, ou celui de la Console.
  // La manette y devient une souris (pointeur.rs).
  const FAVORIS = [
    ["YouTube", "https://www.youtube.com", "#ff0033"],
    ["Twitch", "https://www.twitch.tv", "#9146ff"],
    ["Xbox Cloud Gaming", "https://www.xbox.com/fr-FR/play", "#107c10"],
    ["GeForce NOW", "https://play.geforcenow.com", "#76b900"],
    ["Discord", "https://discord.com/app", "#5865f2"],
    ["Google", "https://www.google.com", "#4285f4"],
    ["Wikipédia", "https://fr.wikipedia.org", "#636466"],
    ["Reddit", "https://www.reddit.com", "#ff4500"],
  ];

  function adresseDe(texte) {
    const t = texte.trim();
    if (!t) return null;
    if (/^https?:\/\//i.test(t)) return t.replace(/^http:/i, "https:");
    if (/^[^\s]+\.[a-z]{2,}(\/.*)?$/i.test(t)) return `https://${t}`;
    return `https://duckduckgo.com/?q=${encodeURIComponent(t)}`;
  }

  async function ouvrirSite(url, nom) {
    const hist = lire("console.web", []).filter((h) => h.url !== url);
    hist.unshift({ url, nom: nom || url.replace(/^https?:\/\//, "").replace(/\/$/, "") });
    localStorage.setItem("console.web", JSON.stringify(hist.slice(0, 8)));
    try {
      await pont.appeler("console_ouvrir_web", { url, appli: false, tele: false });
      if (pont.SIMULE) navigateurSimule(url);
    } catch (e) { toast(String(e.message || e)); }
  }

  function navigateur() {
    if (couches.some((c) => c.noeud.classList.contains("ecran-web"))) return;
    const n = el("div.couche.ecran-web.defile", { role: "dialog", "aria-label": "Navigateur" });
    let pageOuverte = false;
    const choisir = async (cle) => {
      try { await pont.appeler("console_navigateur_choisir", { cle }); } catch (e) { toast(String(e.message || e)); return; }
      navigateurs.choisi = cle;
      toast(`Le web s'ouvrira dans ${navigateurs.liste.find((x) => x.cle === cle).nom}.`);
      remplir();
    };
    const puceNavigateur = (x) => {
      const p = x.flatpak && enCours.get(x.flatpak);
      return x.installe
        ? el("button.puce", { type: "button", role: "radio", "data-f": "", "data-cle": `nav-${x.cle}`, "data-aide": "Choisir", "aria-checked": String(navigateurs.choisi === x.cle), "aria-pressed": String(navigateurs.choisi === x.cle), onclick: () => choisir(x.cle) }, x.nom)
        : el("button.puce.a-installer", { type: "button", "data-f": "", "data-cle": `nav-${x.cle}`, "data-aide": "Installer", onclick: () => !p && installerFlatpak(x.flatpak, x.nom) }, icone("paquet"), p ? `${x.nom} · ${p.part} %` : `Installer ${x.nom}`);
    };
    const remplir = () => {
      const garde = focus2.actuel && n.contains(focus2.actuel) ? focus2.actuel.dataset.cle : null;
      const hist = lire("console.web", []);
      const site = (cle, nom, url, couleur, sous) => {
        const b = el("button.site", { type: "button", "data-f": "", "data-cle": cle, "data-aide": "Ouvrir", style: `--c:${couleur}`, onclick: () => ouvrirSite(url, nom) },
          el("span.site-lettre", nom.slice(0, 1).toUpperCase()), el("b", nom), sous ? el("small", sous) : null);
        return b;
      };
      n.replaceChildren(...[
        el("div.entete-page.haut-de-page", icone("globe"), el("h1", "Navigateur")),
        el("button.champ-recherche.adresse", { type: "button", "data-f": "", "data-cle": "adresse", "data-aide": "Écrire", onclick: () => clavier.ouvrir({
          titre: "Adresse ou recherche", indice: "youtube.com, ou ce que tu cherches", max: 120,
          surValider: (v) => { const u = adresseDe(v); if (u) ouvrirSite(u); },
        }) }, icone("loupe"), el("span.indice", "Une adresse, ou ce que tu cherches…"), picto("y")),
        pageOuverte ? el("div.page-ouverte", { "data-groupe": "page-ouverte" }, el("b", "Une page est restée ouverte"),
          el("button.bouton", { type: "button", "data-f": "", "data-cle": "page-reprendre", "data-aide": "Reprendre", onclick: () => pont.appeler("console_page_reprendre", {}).catch((e) => toast(String(e.message || e))) }, icone("jouer"), "Reprendre la page"),
          el("button.bouton", { type: "button", "data-f": "", "data-cle": "page-fermer", "data-aide": "Fermer", onclick: async () => { await pont.appeler("console_page_fermer", {}).catch(() => {}); pageOuverte = false; remplir(); } }, icone("croix"), "Fermer la page")) : null,
        el("h2.titre-section", "Favoris"),
        el("div.sites", { "data-groupe": "favoris" }, ...FAVORIS.map(([nom, url, c], i) => site(`fav-${i}`, nom, url, c))),
        hist.length ? el("h2.titre-section", "Derniers sites") : null,
        hist.length ? el("div.sites", { "data-groupe": "historique" }, ...hist.map((h, i) => site(`hist-${i}`, h.nom, h.url, couleursDe(h.nom)[1], h.url.replace(/^https?:\/\//, "").slice(0, 40)))) : null,
        navigateurs ? el("h2.titre-section", "Ouvrir avec") : null,
        navigateurs ? el("div.puces", { "data-groupe": "navigateurs", role: "radiogroup", "aria-label": "Navigateur" }, ...navigateurs.liste.map(puceNavigateur)) : null,
        el("div.aide-web",
          el("b", "Dans une page"),
          el("span", picto("stick"), "Stick gauche : la souris"), el("span", picto("a"), "Cliquer"), el("span", picto("droite"), "Stick droit : défiler"),
          el("span", picto("b"), "Page précédente"), el("span", picto("y"), "Écrire"), el("span", picto("lb"), picto("rb"), "Onglets"), el("span", picto("guide"), "Revenir ici")),
      ].filter(Boolean));
      const f = garde && n.querySelector(`[data-cle="${CSS.escape(garde)}"]`);
      if (f && couches[couches.length - 1].noeud === n) focus2.poser(f, { defiler: false });
    };
    remplir();
    Promise.all([chargerApplications(), pont.appeler("console_page_ouverte", {}).catch(() => false)]).then(([, o]) => { pageOuverte = !!o; if (document.body.contains(n)) remplir(); });
    const c = ouvrirCouche(n);
    c.redessiner = remplir;
    c.chercher = () => n.querySelector('[data-cle="adresse"]').click();
  }

  /** Dans la maquette : la page ne s'ouvre pas, on montre ce qui se passerait. */
  function navigateurSimule(url) {
    const n = el("div.couche.web-simule", { role: "dialog", "aria-label": url },
      el("div.web-barre", icone("globe"), el("span", url)),
      el("div.web-centre", el("span.etiquette", "Maquette"), el("h2", "Ça s'ouvrirait ici, en plein écran"),
        el("p", "Dans grenOS : stick gauche = la souris (un petit rond), A = cliquer, stick droit = défiler, B = page précédente. Un clavier s'ouvre quand on clique dans un champ de texte. Xbox = revenir à la Console."),
        el("button.bouton", { type: "button", "data-f": "", "data-cle": "web-retour", "data-aide": "Revenir", onclick: () => fermerCouche(n) }, picto("guide"), "Revenir à la Console")));
    ouvrirCouche(n);
  }

  // ----------------------------------------------------------- menu rapide
  async function veille() {
    // La manette ne pourra pas rallumer le PC ? On le dit avant, pas après.
    const p = await pont.appeler("console_reveil_pret", {}).catch(() => null);
    if (p && !(p.usb && p.autorise)) {
      const raison = p.usb ? "Le réveil par la manette est coupé (Réglages → Manette)." : p.sans_fil ? "Ta manette est en Bluetooth : elle ne peut pas réveiller le PC. En câble USB, ou avec l'adaptateur Xbox, oui." : "Aucune manette branchée en USB ne peut réveiller le PC.";
      const choix = await dialogue({ titre: "Mettre en veille ?", texte: `${raison} Il faudra le bouton du boîtier.`, boutons: [["veille", "Mettre en veille", "principal"], ["annuler", "Annuler"]] });
      if (choix !== "veille") return;
    }
    const r = await pont.appeler("console_veille", {}).catch((e) => { toast(String(e.message || e)); return null; });
    if (r) toast(pont.SIMULE ? `Simulé : le PC se mettrait en veille.${reveil.actif ? " Une touche de la manette le réveillerait." : ""}` : "Mise en veille…", r.geste);
  }

  async function eteindre() {
    const choix = await dialogue({ titre: "Éteindre le PC ?", texte: ouvert ? `${ouvert.nom} est encore ouvert : ce qui n'est pas sauvegardé sera perdu.` : "Pour le rallumer, il faudra le bouton du boîtier.",
      boutons: [["annuler", "Annuler", "principal"], ["eteindre", "Éteindre", "danger"]] });
    if (choix !== "eteindre") return;
    const r = await pont.appeler("console_eteindre", {}).catch((e) => { toast(String(e.message || e)); return null; });
    if (r) toast(pont.SIMULE ? "Simulé : le PC s'éteindrait." : "Le PC s'éteint…", r.geste);
  }

  function menuRapide() {
    if (couches.some((c) => c.noeud.classList.contains("menu-rapide"))) return;
    const entreeMenu = (cle, ic, texte, faire) => el("button.menu-entree", { type: "button", "data-f": "", "data-cle": cle, onclick: faire }, icone(ic), el("span", texte));
    let n = null;
    n = el("div.couche.menu-rapide", { role: "dialog", "aria-label": "Menu" },
      el("div.menu-panneau",
        el("div.menu-tete", el("b", "grenOS Console"), el("span", D.heure.textContent)),
        ouvert ? el("div.menu-jeu", el("small", "En cours"), el("b", ouvert.nom)) : null,
        ouvert ? entreeMenu("m-reprendre", "jouer", `Reprendre ${ouvert.nom}`, () => { fermerCouche(n); reprendre(); }) : null,
        ouvert ? entreeMenu("m-fermer", "croix", `Fermer ${ouvert.nom}`, () => { fermerCouche(n); fermerJeu(); }) : null,
        entreeMenu("m-accueil", "maison", "Accueil", () => allerA("accueil")),
        entreeMenu("m-amis", "amis", "Amis", () => { fermerCouche(n); panneauAmis(); }),
        entreeMenu("m-arriere", "grille", "En arrière-plan", () => { fermerCouche(n); panneauArriere(); }),
        entreeMenu("m-chercher", "loupe", "Rechercher", () => { fermerCouche(n); recherche(); }),
        attendGrenos() || maj.console || (maj.grenos && maj.grenos.arme) ? entreeMenu("m-maj", "github", "Mettre à jour", voirMaj) : null,
        entreeMenu("m-bureau", "bureau", "Revenir sur grenOS", () => { fermerCouche(n); bureau(); }),
        entreeMenu("m-web", "globe", "Navigateur", () => { fermerCouche(n); navigateur(); }),
        el("div.menu-alim", { "data-groupe": "menu-alim" },
          entreeMenu("m-veille", "lune", "Mettre en veille", () => { fermerCouche(n); veille(); }),
          entreeMenu("m-eteindre", "eteindre", "Éteindre", () => { fermerCouche(n); eteindre(); }))));
    n.addEventListener("click", (e) => { if (e.target === n) fermerCouche(n); });
    if (couches.some((c) => c.tuto)) n.classList.add("devant");
    ouvrirCouche(n).boucle = true;
  }

  // ------------------------------------------------------ en arrière-plan
  // Steam, Epic, Heroic restent ouverts pour les jeux, sans se montrer ; les
  // applications aussi. Ici on les voit tous, on y va, ou on les ferme.
  const LETTRES_ARRIERE = { steam: "#1b6fb3", epic: "#4b5563", heroic: "#7c3aed" };
  function panneauArriere() {
    if (couches.some((c) => c.noeud.classList.contains("panneau-arriere"))) return;
    const panneau = el("div.panneau-lateral.defile");
    const n = el("div.couche.panneau-arriere", { role: "dialog", "aria-label": "En arrière-plan" }, panneau);
    const enFermeture = new Set();
    let liste = null;
    const fermer = async (a) => {
      if (enFermeture.has(a.cle)) return;
      if (a.jeu && ouvert) {
        const choix = await dialogue({ titre: `Fermer ${a.nom} ?`, texte: `${ouvert.nom} passe par ${a.nom} : le jeu se fermera sans doute avec lui.`, boutons: [["annuler", "Annuler", "principal"], ["fermer", `Fermer ${a.nom}`, "danger"]] });
        if (choix !== "fermer") return;
      }
      enFermeture.add(a.cle);
      remplir();
      try { await pont.appeler("console_arriere_fermer", { cle: a.cle }); toast(`${a.nom} : fermé.`); }
      catch (e) { toast(String(e.message || e)); }
      enFermeture.delete(a.cle);
      charger2();
    };
    const voir = (a) => pont.appeler("console_arriere_voir", { cle: a.cle }).then(() => { if (pont.SIMULE) navigateurSimule(a.nom); else fermerCouche(n); }).catch((e) => toast(String(e.message || e)));
    const ligne = (a) => {
      const b = el("button.ligne-ami", { type: "button", "data-f": "", "data-cle": `ar-${a.cle}`, "data-aide": "Voir", "data-x": "Fermer", onclick: () => voir(a) },
        el("span.avatar", { style: `background:${LETTRES_ARRIERE[a.cle] || couleursDe(a.nom)[1]}`, "aria-hidden": "true" }, a.nom.slice(0, 1).toUpperCase()),
        el("div", el("b", a.nom), el("small", enFermeture.has(a.cle) ? "Fermeture…" : a.detail)),
        a.jeu ? el("span.marque-plateforme", "Pour ton jeu") : null);
      b._fiche = () => fermer(a);
      return b;
    };
    const remplir = () => {
      const garde = focus2.actuel && n.contains(focus2.actuel) ? focus2.actuel.dataset.cle : null;
      panneau.replaceChildren(
        el("div.panneau-tete", el("h2", "En arrière-plan"), el("small", "Ouvert sans gêner tes jeux")),
        ...(liste === null ? [el("p.indice-grand", "Un instant…")] : liste.length ? liste.map(ligne) : [el("p.indice-grand", "Rien d'autre n'est ouvert.")]),
        ...(liste && liste.length ? [el("div.arriere-aide", el("span", picto("a"), "Voir"), el("span", picto("x"), "Fermer"), el("span", picto("b"), "Retour"))] : []));
      if (couches.length && couches[couches.length - 1].noeud === n) focus2.retrouver(garde);
    };
    const charger2 = async () => { liste = await pont.appeler("console_arriere", {}).catch(() => []); if (document.body.contains(n)) remplir(); };
    n.addEventListener("click", (e) => { if (e.target === n) fermerCouche(n); });
    ouvrirCouche(n, { focus: false });
    remplir();
    charger2();
  }

  // --------------------------------------------------------------- toasts
  function toast(texte, geste) {
    const t = el("div.toast", el("span", texte), pont.SIMULE && geste ? el("code", geste) : null);
    D.toasts.append(t);
    formeVolet();
    while (D.toasts.children.length > 3) D.toasts.firstChild.remove();
    setTimeout(() => { t.classList.add("sortie"); setTimeout(() => { t.remove(); formeVolet(); }, 300); }, 5200);
  }

  // -------------------------------------------------------- le tutoriel
  // Au tout premier lancement, et à la demande (Réglages → Aide).
  const ETAPES = [
    { titre: "Bienvenue dans grenOS Console", texte: "Tes jeux en grand, à la manette, comme sur une console. Ce petit guide prend une minute.", pictos: [["manette-grande", ""]] },
    { titre: "Se déplacer", texte: "La croix ou le stick gauche déplacent le cadre lumineux d'une tuile à l'autre. Tiens-les : ça va plus vite.", pictos: [["croix", "Croix"], ["stick", "Stick gauche"]] },
    { titre: "Choisir, revenir", texte: "A choisit : un jeu se lance, une fiche s'ouvre. B revient en arrière.", pictos: [["a", "Choisir, jouer"], ["b", "Revenir"]] },
    { titre: "Aller plus vite", texte: "X ouvre les détails d'un jeu. Y cherche, avec un clavier AZERTY et ses accents. LB et RB changent d'onglet.", pictos: [["x", "Détails"], ["y", "Rechercher"], ["lb", ""], ["rb", "Onglets"]] },
    { titre: "Le bouton Xbox", texte: "Ici, il ouvre le menu. Pendant un jeu, il ouvre un volet par-dessus, sans le fermer. Pendant un chargement, il permet d'annuler. Et depuis le bureau, il te ramène ici.", pictos: [["guide", "Le menu, partout"]] },
    { titre: "Éteindre le PC", texte: "Appuie sur le bouton Xbox, puis une fois vers le haut : tu es sur « Éteindre ». Valide avec A, et confirme. À côté, « Mettre en veille » : le PC se rallume avec le bouton Xbox, si la manette est en USB ou sur l'adaptateur Xbox.", pictos: [["guide", "1. Le menu"], ["eteindre-menu", ""], ["a", "3. Valider"]] },
    { titre: "Tes applications", texte: "Spotify, YouTube, Discord ou ton navigateur s'ouvrent par-dessus le jeu, sans le fermer. Le stick déplace un petit rond, A clique, et un clavier s'ouvre quand tu cliques dans un champ de texte.", pictos: [["stick", "Viser"], ["a", "Cliquer"], ["y", "Écrire"]] },
    { titre: "Tes amis, et le bureau", texte: "Le bouton Vue (deux carrés) montre tes amis Steam ; X sur l'un d'eux pour lui écrire. Rien à régler : ils viennent du compte connecté dans Steam. Le bureau grenOS est dans le menu du bouton Xbox.", pictos: [["vue", "Amis"], ["x", "Écrire"], ["guide", "Menu"]] },
    { titre: "C'est parti !", texte: "Texte trop petit ? Réglages → Lisibilité et confort. Tu peux revoir ce guide dans Réglages → Aide.", pictos: [] },
  ];

  /** Le bas du menu, en petit, avec « Éteindre » choisi. */
  function menuEnPetit() {
    return el("div.tuto-picto", el("div.tuto-menu", { "aria-hidden": "true" },
      el("span", icone("maison"), "Accueil"), el("span", icone("amis"), "Amis"), el("span.trait"),
      el("span", icone("lune"), "Mettre en veille"), el("span.choisi", icone("eteindre"), "Éteindre")), el("span", picto("haut"), " 2. Vers le haut"));
  }

  function tutoriel(force = false, depart = 0) {
    if (!force && localStorage.getItem("console.tuto") === "vu") return;
    let i = depart;
    const n = el("div.couche.tuto", { role: "dialog", "aria-label": "Guide de départ" });
    const finir = () => { localStorage.setItem("console.tuto", "vu"); fermerCouche(n); };
    const montrer = () => {
      const e = ETAPES[i];
      const dernier = i === ETAPES.length - 1;
      n.replaceChildren(el("div.tuto-boite",
        el("div.tuto-visuel", ...(e.pictos.length ? e.pictos.map(([b, t]) => b === "eteindre-menu" ? menuEnPetit() : el("div.tuto-picto", b === "manette-grande" ? icone("manette") : picto(b), t ? el("span", t) : null)) : [el("div.tuto-picto", icone("etoile"))])),
        el("span.etiquette", `${i + 1} / ${ETAPES.length}`),
        el("h1", e.titre), el("p", e.texte),
        el("div.tuto-points", ...ETAPES.map((_, k) => el(`i${k === i ? ".actif" : k < i ? ".fait" : ""}`))),
        el("div.tuto-boutons", { "data-groupe": "tuto" },
          i > 0 ? el("button.bouton", { type: "button", "data-f": "", "data-cle": "t-avant", "data-aide": "Précédent", onclick: () => { i--; montrer(); } }, picto("b"), "Précédent") : null,
          el("button.bouton.principal", { type: "button", "data-f": "", "data-cle": "t-suite", "data-aide": dernier ? "Commencer" : "Suivant", onclick: () => { if (dernier) finir(); else { i++; montrer(); } } }, picto("a"), dernier ? "Commencer" : "Suivant"),
          !dernier ? el("button.bouton.discret", { type: "button", "data-f": "", "data-cle": "t-passer", "data-aide": "Passer le guide", onclick: finir }, picto("menu"), "Passer") : null)));
      focus2.poser(n.querySelector('[data-cle="t-suite"]'), { defiler: false });
    };
    const c = ouvrirCouche(n, { focus: false });
    c.tuto = true;
    c.sansAide = true;
    c.retourArriere = () => { if (i > 0) { i--; montrer(); } };
    c.passer = finir;
    montrer();
    majAide();
  }

  // --------------------------------------------------------------- gestes
  // L'appui se voit : l'élément s'enfonce, une onde lumineuse en part.
  function appuyer(n) {
    n.classList.remove("appui");
    void n.offsetWidth;
    n.classList.add("appui");
    setTimeout(() => n.classList.remove("appui"), 450);
  }
  document.addEventListener("pointerdown", (e) => {
    const n = e.target.closest && e.target.closest("[data-f]");
    if (n) appuyer(n);
  });

  function geste(nom) {
    const haut = couches[couches.length - 1];
    if (nom !== "haut" && nom !== "bas") toutDeSuite();
    switch (nom) {
      case "haut": case "bas": case "gauche": case "droite": {
        const n = focus2.actuel;
        if (n && n._glisser && (nom === "gauche" || nom === "droite")) { n._glisser(nom === "droite" ? 1 : -1); entree.vibrer(20, 0.15); return true; }
        // Du menu des Réglages vers la droite : la première ligne, pas celle d'en
        // face (« Désinstaller » était en face de « Mises à jour »).
        if (nom === "droite" && !couches.length && focus2.actuel && focus2.actuel.dataset.section) { focus2.premier(D.reglagesDroite); break; }
        if (focus2.deplacer(nom)) return true;
        // Dans le menu, « haut » depuis la première ligne va à la dernière
        // (éteindre), et « bas » depuis la dernière revient en haut.
        if (haut && haut.boucle && (nom === "haut" || nom === "bas")) {
          const tous = haut.noeud.querySelectorAll("[data-f]");
          focus2.poser(tous[nom === "haut" ? tous.length - 1 : 0]);
        } else entree.vibrer(30, 0.15);
        return true;
      }
      case "a": {
        const n = focus2.actuel;
        if (!n) return true;
        appuyer(n);
        entree.vibrer(25, 0.2);
        // Le temps de voir l'appui avant que l'écran change.
        setTimeout(() => n.click(), 60);
        return true;
      }
      case "b":
        if (haut) {
          if (haut.superpose) fermerVolet(true);
          else if (haut.tuto) haut.retourArriere();
          else if (haut.annuler) haut.annuler();
          else if (haut.noeud.classList.contains("lancement") || haut.noeud.classList.contains("chargement-bureau")) { /* on attend */ }
          else if (haut.enJeu || haut.bureau) { /* B appartient au jeu ou au bureau : seul le bouton Xbox revient */ }
          else fermerCouche(haut.noeud);
        } else if (onglet !== "accueil") allerA("accueil");
        else entree.vibrer(40, 0.2);
        return true;
      case "x":
        if (haut && haut.attente) return true;
        if (focus2.actuel && focus2.actuel._fiche) focus2.actuel._fiche();
        return true;
      case "y":
        if (!haut) recherche();
        else if (haut.chercher) haut.chercher();
        return true;
      case "lb": case "rb": {
        if (haut && haut.superpose) { haut.basculer(); return true; }
        if (haut) return true;
        const i = ONGLETS.findIndex(([c]) => c === onglet);
        const j = (i + (nom === "rb" ? 1 : -1) + ONGLETS.length) % ONGLETS.length;
        allerA(ONGLETS[j][0]);
        return true;
      }
      case "vue":
        if (haut && haut.noeud.classList.contains("panneau-amis")) fermerCouche(haut.noeud);
        else if (!haut || !(haut.tuto || haut.enJeu || haut.bureau || haut.sansAide)) panneauAmis();
        return true;
      case "menu":
        if (haut && haut.tuto) { haut.passer(); return true; }
        // Pour une manette sans bouton Xbox ; partout, on montre le bouton Xbox.
        return geste("guide");
      case "guide":
        // Un chargement : son menu, pour l'annuler.
        if (attente && haut && (haut.attente || haut.menuAttente)) { menuAttente(); return true; }
        if (haut && haut.superpose) { fermerVolet(true); return true; }
        // En jeu (maquette) : le volet par-dessus le jeu.
        if (haut && haut.enJeu) { superposer(); return true; }
        // Depuis le bureau : revenir à la Console.
        if (haut && haut.bureau) {
          fermerCouche(haut.noeud);
          onglet = "accueil";
          dessiner(ouvert ? "heros-reprendre" : null);
        } else if (haut && haut.noeud.classList.contains("menu-rapide")) fermerCouche(haut.noeud);
        else if (haut && haut.noeud.classList.contains("chargement-bureau")) { /* il part déjà */ }
        else {
          // Il marche partout : une question ouverte vaut « Annuler », et le menu
          // s'ouvre aussi par-dessus le guide de départ.
          if (haut && haut.annuler) haut.annuler();
          menuRapide();
        }
        return true;
      default:
        return false;
    }
  }
  entree.ecouter(geste);

  /** Une ligne dans le journal de l'application (stderr), pour comprendre un souci. */
  function journal(texte) {
    if (!pont.SIMULE) pont.appeler("console_journal", { texte }).catch(() => {});
  }

  // ------------------------------------------------------- rafraîchir
  /** Ce qui se voit de la bibliothèque : si rien n'a changé, on ne redessine pas
   *  (la page sautait toutes les dix secondes sous le cadre). */
  const empreinte = (v) => JSON.stringify([v.bibliotheque, v.compte, v.steam, v.heroic, v.epic, v.jeux.filter((j) => j.installe).map((j) => j.cle), v.plateformes.filter((x) => x.installe).map((x) => x.cle)]);
  let enRafraichir = false;

  async function rafraichir({ force = true } = {}) {
    if (enRafraichir && !force) return;
    enRafraichir = true;
    const neuve = await pont.appeler("lance_vue", { images: false }).catch(() => null);
    enRafraichir = false;
    if (!neuve) return;
    const pareille = vue && empreinte(vue) === empreinte(neuve);
    const avant = vue ? new Set(vue.bibliotheque.map((b) => `${b.origine}|${b.id}`)) : null;
    vue = neuve;
    if (pareille && !force) return;
    if (avant) {
      const arrives = vue.bibliotheque.filter((b) => !avant.has(`${b.origine}|${b.id}`));
      if (arrives.length) toast(`${arrives.map((b) => b.nom).join(", ")} : prêt à jouer.`);
    }
    if (clavier.ouvert) return;
    redessinerEnPlace();
  }

  pont.ecouter("lance-progres", (p) => { enCours.set(p.identifiant, p); redessinerEnPlace(); });
  pont.ecouter("lance-fin", async (f) => { enCours.delete(f.identifiant); toast(f.texte); await chargerApplications(); rafraichir(); });
  pont.ecouter("installation", (a) => {
    const id = [...enCours.keys()].find((k) => enCours.get(k).cle === a.cle);
    if (!id) return;
    if (a.fin) { enCours.delete(id); toast(a.bien ? "Installé." : "L'installation a échoué."); rafraichir(); return; }
    enCours.set(id, { ...enCours.get(id), part: a.part ?? enCours.get(id).part, texte: a.texte || enCours.get(id).texte });
    redessinerEnPlace();
  });
  pont.ecouter("bibliotheque-changee", () => rafraichir());
  // Dans grenOS : le bouton Xbox, lu par Rust même quand un jeu a l'écran.
  // Rust a fait revenir la Console (bouton Xbox pendant un jeu ou sur le
  // bureau) : le volet si un jeu est ouvert, l'accueil sinon.
  pont.ecouter("console-revenue", async (volet) => {
    entree.absorber();
    // Le jeu est à l'écran : plus rien ne charge. Sinon on revient d'un lanceur
    // montré en route : son menu dit quoi faire.
    if (attente && volet) charge();
    if (attente) { if (!attente.menu) menuAttente(); return; }
    // `volet` : la page le dessine tout de suite, puis Rust montre la fenêtre
    // par-dessus le jeu, sans lui prendre le focus (formeVolet).
    if (volet) superposer();
    // Le jeu lancé ailleurs (Steam, GrenLaunch), ou oublié par la page : on
    // demande à Rust ce qui tourne, et on le retrouve dans la bibliothèque.
    if (!ouvert) {
      const r = await pont.appeler("console_jeu_ouvert", {}).catch(() => null);
      const b = r && r.jeu && vue.bibliotheque.find((x) => x.origine === r.jeu.origine && x.id === r.jeu.id);
      if (b) {
        ouvert = { origine: b.origine, id: b.id, nom: b.nom, appid: appidDe(b) };
        majBarre();
        const c = volet && couches.find((x) => x.superpose);
        if (c) { fermerCouche(c.noeud); superposer(); }
      }
    }
    chargerAmis();
    journal(`revenue : ${ouvert ? "volet sur " + ouvert.nom : "accueil (aucun jeu ouvert)"}`);
    const etatApplis = JSON.stringify(applications);
    chargerApplications().then(() => { if (!ouvert && !couches.length && onglet === "accueil" && JSON.stringify(applications) !== etatApplis) dessiner(); });
    // Sans jeu : on retrouve la Console là où on l'avait laissée.
    if (!volet) document.body.classList.remove("superpose");
  });
  // Tous les gestes de la manette viennent de Rust (manette.rs).
  entree.brancher(pont);
  pont.ecouter("console-endormie", (oui) => entree.endormir(oui));
  // Un jeu fermé de lui-même (on a quitté depuis son menu).
  pont.ecouter("console-jeu-ferme", () => {
    ouvert = null;
    const c = couches.find((x) => x.superpose);
    if (c) fermerCouche(c.noeud);
    document.body.classList.remove("superpose");
    charge();
    majBarre();
    if (!couches.length) dessiner();
  });

  (async function () {
    cadre();
    // La page d'abord, avec ce qui se lit sur ce PC. Les amis, Discord, l'état des
    // applications arrivent ensuite, chacun à son rythme : un réseau lent faisait
    // attendre jusqu'à vingt secondes devant le chargement.
    // Les amis de la dernière fois, le temps que Steam réponde : la page ne bouge
    // pas quand ils arrivent.
    amis = lire("console.amis", null);
    vue = await pont.appeler("lance_vue", { images: false });
    dessiner();
    focus2.premier(D.page);
    tutoriel();
    // Deux images plus tard, la page est vraiment à l'écran.
    requestAnimationFrame(() => requestAnimationFrame(() => pont.appeler("console_prete", {}).catch(() => {})));
    const accueil = () => { if (couches.length || clavier.ouvert) perimee = true; else if (onglet === "accueil") dessiner(); };
    pont.appeler("console_etat", {}).then((etat) => {
      maj.version = etat.version;
      // Dans grenOS, l'état réel du réveil (la règle du paquet) fait foi.
      if (etat.reveil === true || etat.reveil === false) localStorage.setItem("console.reveil-manette", etat.reveil ? "1" : "0");
    }).catch(() => {});
    pont.appeler("console_demarrage", {}).then((d) => { demarrage = d.choix; }).catch(() => {});
    pont.appeler("console_jeu_ouvert", {}).then((jeu) => {
      // Un jeu déjà ouvert : seulement s'il est dans la bibliothèque (une
      // application Flatpak comme Discord n'est pas un jeu).
      const b = !ouvert && jeu && jeu.jeu && vue.bibliotheque.find((x) => x.origine === jeu.jeu.origine && x.id === jeu.jeu.id);
      if (b) { ouvert = { origine: b.origine, id: b.id, nom: b.nom, appid: appidDe(b) }; accueil(); majBarre(); }
    }).catch(() => {});
    chargerApplications().then(accueil);
    chargerAmis();
    chargerDiscord();
    chargerCompteDiscord().then(() => dessinerSection("amis"));
    // Steam se prépare pendant qu'on choisit son jeu.
    if (CONFORT.steamPret && vue.steam) setTimeout(() => pont.appeler("console_steam_pret", {}).catch(() => {}), 3000);
    // Dans grenOS, comme GrenLaunch : relire la bibliothèque toutes les dix
    // secondes, pour voir arriver ce que Steam ou Heroic installent ; les
    // amis toutes les minutes, seulement tant que la Console est à l'écran.
    guetterMaj();
    if (!pont.SIMULE) {
      // grenOS cherche une minute après l'allumage : on relit son résultat.
      setInterval(guetterMaj, 120000);
      setInterval(() => { if (!document.hidden && !clavier.ouvert) rafraichir({ force: false }); }, 10000);
      setInterval(() => { if (!document.hidden) chargerAmis(); }, 45000);
    }
  })();
})();
