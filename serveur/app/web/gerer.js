// GrenServeurs : tous les serveurs d'un coup d'œil, chacun en détail, et les
// commandes pour plusieurs à la fois.
"use strict";

function pageGerer() {
  // Chaque serveur : sa fiche, plus { etat, erreur, console } vus d'ici.
  let serveurs = [];
  let vue = { nom: "tous" };
  let onglet = null; // l'onglet ouvert : { page, maj?, lacher? }

  const menu = el("nav.gs-menu", { "aria-label": "Serveurs" });
  const corps = el("main.gs-corps");
  document.body.append(el("div.gs", el("aside.gs-cote", el("header.tete", el("div.logo", svg("serveur")), el("h1", "GrenServeurs")), menu, bouton("Ajouter un serveur", "plus", ajouter, ".principal"), bouton("Faire de ce PC un serveur", "serveur", () => devenir("hote"), ".discret.petit")), corps));

  // ---- L'état de chacun ------------------------------------------------------
  // Toutes les 5 s pour ce qu'on regarde, 30 s sinon. Chacun à son rythme : un
  // serveur éteint ne retarde personne.
  const regarde = (s) => vue.nom === "tous" || vue.s === s;
  async function interroger(s) {
    clearTimeout(s.minuteur);
    if (document.hidden || !serveurs.includes(s)) return;
    const tour = (s.tour = (s.tour || 0) + 1);
    try {
      const e = await api.appeler("demander", { id: s.id, op: "etat", args: {} });
      if (s.tour !== tour) return;
      s.etat = e;
      s.erreur = null;
    } catch (e) {
      if (s.tour !== tour) return;
      s.erreur = String(e);
    }
    if (!serveurs.includes(s)) return;
    s.minuteur = setTimeout(() => interroger(s), regarde(s) ? (s.erreur ? 10000 : 5000) : 30000);
    rafraichir(s);
  }
  let cache = null;
  document.addEventListener("visibilitychange", () => {
    clearTimeout(cache);
    if (document.hidden) cache = setTimeout(() => api.appeler("raccrocher"), 60000);
    else serveurs.forEach(interroger);
  });

  function rafraichir(s) {
    dessinerMenu();
    if (vue.nom === "tous") s.carte?.replaceChildren(...carte(s));
    else if (vue.nom === "apercu") onglet?.maj();
    else if (vue.s === s) { entete(); if (s.erreur ? !vue.erreur : vue.erreur) ouvrir(s, vue.onglet); else onglet?.maj?.(); }
  }

  // ---- Le menu ---------------------------------------------------------------
  const point = (s) => el(`span.point${s.erreur ? ".rouge" : s.etat ? ".vert" : ""}`, { title: s.erreur || (s.etat ? "En ligne" : "Connexion…") });
  function dessinerMenu() {
    const x = (actif, action, ...c) => el("button.gs-lien", { "aria-current": actif ? "page" : false, onclick: action }, ...c);
    const focus = [...menu.children].indexOf(document.activeElement);
    menu.replaceChildren(
      x(vue.nom === "apercu", apercu, svg("apercu"), "Aperçu"),
      x(vue.nom === "tous", tous, svg("grille"), "Tous les serveurs"),
      x(vue.nom === "commandes", commandes, svg("terminal"), "Commandes"),
      x(vue.nom === "partage", partage, svg("reunir"), "Stockage commun"),
      x(vue.nom === "ia", ia, svg("ia"), "IA"),
      ...serveurs.map((s) => x(vue.s === s, () => ouvrir(s), point(s), el("span.gs-nom", s.nom), s.etat?.maj > 0 && el("span.gs-maj", { title: "Mises à jour" }, s.etat.maj))));
    menu.children[focus]?.focus();
  }

  // ---- L'aperçu --------------------------------------------------------------
  function apercu() {
    vue = { nom: "apercu" };
    onglet = null;
    dessinerMenu();
    if (!serveurs.length) { accueil(); return; }
    onglet = pageApercu(() => serveurs, ouvrir);
    corps.replaceChildren(el("header.gs-entete", el("h2", "Aperçu")), onglet.page);
    serveurs.forEach(interroger);
  }

  // ---- Tous ------------------------------------------------------------------
  const carte = (s) => [
    el("div.gs-carte-tete", point(s), el("b", s.nom), s.etat?.redemarrer && el("span.badge.alerte", "À redémarrer"), s.etat?.maj > 0 && el("span.badge", `${s.etat.maj} mise${s.etat.maj > 1 ? "s" : ""} à jour`)),
    el("p.note", s.erreur || (s.etat ? `${s.etat.systeme} · ${s.adresse}` : "Connexion…")),
    ...(s.etat && !s.erreur ? [el("div.gs-jauges", jauges(s.etat)), el("div.gs-bas", el("span", svg("reseau"), `${taille(s.etat.recu + s.etat.envoye)}/s`), el("span", `allumé depuis ${duree(s.etat.allume)}`))] : []),
  ];
  function tous() {
    vue = { nom: "tous" };
    onglet = null;
    dessinerMenu();
    if (!serveurs.length) { accueil(); return; }
    corps.replaceChildren(el("header.gs-entete", el("h2", "Tous les serveurs")), el("div.gs-grille", serveurs.map((s) => {
      s.carte = el("button.carte.gs-carte", { onclick: () => ouvrir(s) }, carte(s));
      return s.carte;
    })));
    serveurs.forEach(interroger);
  }
  function accueil() {
    corps.replaceChildren(el("div.gs-accueil", el("span.sv-rond", svg("serveur")), el("h2.titre", "Relie ton premier serveur"),
      el("p.sous", "Un PC sous grenOS Serveur, un conteneur Docker, ou un PC ordinaire avec GrenServeurs."),
      el("ol", el("li", "Sur le serveur, tape ", el("code", "gren relier"), ". Sur un PC ordinaire, ouvre GrenServeurs et choisis « C'est un serveur »."), el("li", "Il affiche un code de huit signes."), el("li", "Tape ce code ici. C'est tout.")),
      bouton("Ajouter un serveur", "plus", ajouter, ".principal.grand")));
  }

  // ---- Ajouter -----------------------------------------------------------------
  function ajouter() {
    const code = el("input.champ.gs-code", { placeholder: "K7Q2-M9XA", maxlength: "9", spellcheck: "false", autocomplete: "off", "aria-label": "Code" });
    const adresse = el("input.champ", { placeholder: "192.168.1.20", spellcheck: "false", autocomplete: "off", "aria-label": "Adresse" });
    const lien = el("textarea.champ", { rows: "3", spellcheck: "false", "aria-label": "Lien" });
    const commande = el("code.gs-copie", "…");
    const erreur = el("p.erreur", { role: "alert" });
    let loin = false;
    code.addEventListener("input", () => {
      const v = code.value.toUpperCase().replace(/[^0-9A-Z]/g, "").slice(0, 8);
      code.value = v.length > 4 ? `${v.slice(0, 4)}-${v.slice(4)}` : v;
    });
    const proche = el("div.gs-pas", el("p.sous", "Sur le serveur, tape ", el("code", "gren relier"), " (ou, dans GrenServeurs, « C'est un serveur »), puis recopie le code :"), code,
      el("details", el("summary", "Il n'est pas trouvé"), el("p.note", "Il est cherché sur ton réseau, sur celui de ta box, et dans les autres mesh de la maison. Un mesh doit avoir l'UPnP allumé. Sinon, donne son adresse ; dans Docker, celle du PC qui le fait tourner."), adresse));
    const distant = el("div.gs-pas", el("p.sous", "Pour un serveur loué, sans code. Dans son terminal, colle :"), commande,
      el("p.sous", "Il répond par un lien. Colle-le ici, avec l'adresse du serveur :"), lien, adresse.cloneNode());
    distant.hidden = true;
    const bascule = bouton("Serveur loué ?", null, async () => {
      loin = !loin;
      proche.hidden = loin;
      distant.hidden = !loin;
      erreur.textContent = "";
      bascule.textContent = loin ? "J'ai un code" : "Serveur loué ?";
      if (loin) commande.textContent = await api.appeler("ma_cle").then((k) => `grenserveur autoriser '${k}'`).catch(String);
    }, ".discret");
    const valider = async () => {
      erreur.textContent = "";
      ok.disabled = d.fermer.bloque = true;
      ok.textContent = "Je cherche…";
      try {
        const f = await api.appeler("ajouter", { code: loin ? "" : code.value, lien: loin ? lien.value.trim() || "-" : "", adresse: loin ? distant.querySelector("input").value : adresse.value });
        d.fermer();
        toast(`« ${f.nom} » est relié.`);
        await charger();
        ouvrir(serveurs.find((s) => s.id === f.id));
      } catch (e) { erreur.textContent = String(e); }
      ok.disabled = d.fermer.bloque = false;
      ok.textContent = "Relier";
    };
    const ok = bouton("Relier", null, valider, ".principal");
    const d = dialogue("Ajouter un serveur", proche, distant, erreur, el("div.cx-boutons", bascule, el("span.pousse"), bouton("Annuler", null, () => d.fermer(), ".discret"), ok));
    d.boite.addEventListener("keydown", (e) => { if (e.key === "Enter" && e.target.matches("input") && !ok.disabled) valider(); });
  }

  // ---- Un serveur ----------------------------------------------------------------
  const ONGLETS = {
    apercu: ["Aperçu", ongletApercu],
    applis: ["Applications", ongletApplis],
    services: ["Services", ongletServices],
    stockage: ["Stockage", ongletStockage],
    maj: ["Mises à jour", (s) => ongletMaj(s, () => interroger(s))],
    commandes: ["Commandes", (s) => { s.console ||= creerConsole(() => [s]); return { page: s.console.page, entrer: s.console.entrer }; }],
  };
  const tete = el("header.gs-entete");
  function entete() {
    const s = vue.s;
    const bas = s.erreur || (s.etat ? `${s.etat.systeme} · ${s.adresse}` : `Connexion à ${s.adresse}…`);
    const eteindre = !s.erreur && s.etat && !s.etat.conteneur;
    tete.replaceChildren(el("div.gs-titre", el("h2", point(s), s.nom), el("p.note", bas)),
      el("div.gs-outils", outil("Ouvrir un vrai terminal", "terminal", () => api.appeler("terminal", { id: s.id }).catch((e) => toast(e, true))),
        eteindre && outil("Redémarrer", "redemarrer", () => alimentation(s, "redemarrer")), eteindre && outil("Éteindre", "eteindre", () => alimentation(s, "eteindre")),
        outil("Réglages de ce serveur", "crayon", () => reglages(s))));
  }
  function ouvrir(s, nom = "apercu") {
    // Sous Windows, les applications et les mises à jour restent à Windows.
    const permis = Object.keys(ONGLETS).filter((k) => !s.windows || !["applis", "maj"].includes(k));
    if (!permis.includes(nom)) nom = "apercu";
    const avant = vue.s;
    vue = { nom: "serveur", s, onglet: nom, erreur: !!s.erreur };
    dessinerMenu();
    entete();
    onglet = s.erreur ? { page: enPanne(s) } : ONGLETS[nom][1](s);
    corps.replaceChildren(tete, el("div.onglets", { role: "tablist" }, permis.map((k) => el("button.onglet", { role: "tab", "aria-selected": String(k === nom), onclick: () => ouvrir(s, k) }, ONGLETS[k][0]))), el(`div.sv-page${nom === "commandes" ? ".pleine" : ""}`, onglet.page));
    onglet.entrer?.();
    if (avant !== s) interroger(s);
  }
  const enPanne = (s) => el("div.gs-accueil", el("span.sv-rond.rouge", svg("croix")), el("h3", "Il ne répond pas"), el("p.sous", s.erreur), el("div.cx-boutons",
    bouton("Réessayer", "redemarrer", (e) => occupe(e.currentTarget, () => interroger(s))),
    bouton("Le retrouver sur mon réseau", "loupe", (e) => occupe(e.currentTarget, async () => { Object.assign(s, await api.appeler("retrouver", { id: s.id })); toast(`Retrouvé, à l'adresse ${s.adresse}.`); await interroger(s); }), ".principal")));
  function reglages(s) {
    const nom = el("input.champ", { value: s.nom, spellcheck: "false" }), adresse = el("input.champ", { value: s.adresse, spellcheck: "false" }), port = el("input.champ", { value: s.port, inputmode: "numeric" });
    const erreur = el("p.erreur", { role: "alert" });
    const garder = async () => {
      const p = Number(port.value);
      if (!Number.isInteger(p) || p < 1 || p > 65535) { erreur.textContent = "Un port est un nombre de 1 à 65535."; return; }
      try {
        const change = adresse.value.trim() !== s.adresse || p !== s.port;
        Object.assign(s, await api.appeler("modifier", { id: s.id, nom: nom.value.trim(), adresse: change ? adresse.value.trim() : null, port: change ? p : null }));
        d.fermer();
        interroger(s);
        entete();
        dessinerMenu();
      } catch (e) { erreur.textContent = String(e); }
    };
    const d = dialogue(`Réglages de ${s.nom}`, el("label.gs-champ", "Nom", nom), el("label.gs-champ", "Adresse", adresse), el("label.gs-champ", "Port", port), erreur,
      el("div.cx-boutons", bouton("Retirer d'ici", "poubelle", async () => {
        d.fermer();
        if (!await confirmer(`Retirer « ${s.nom} » ?`, "Il disparaît de cette liste. Lui ne change pas : pour qu'il refuse aussi ce PC, tape « gren oublier » chez lui.", "Retirer")) return;
        try { await api.appeler("retirer", { id: s.id }); } catch (e) { toast(e, true); }
        await charger();
        tous();
      }, ".danger"), el("span.pousse"), bouton("Annuler", null, () => d.fermer(), ".discret"), bouton("Enregistrer", null, garder, ".principal")));
  }

  // ---- 100 % commande --------------------------------------------------------------
  const choisis = new Set();
  let grande = null;
  function commandes() {
    vue = { nom: "commandes" };
    onglet = null;
    dessinerMenu();
    if (!serveurs.length) { accueil(); return; }
    grande ||= creerConsole(() => serveurs.filter((s) => choisis.has(s.id)));
    if (!choisis.size) serveurs.forEach((s) => choisis.add(s.id));
    const puces = el("div.gs-puces");
    const dessiner = () => {
      const p = (texte, actif, action) => el("button.puce-filtre", { "aria-pressed": String(actif), onclick: () => { action(); dessiner(); grande.inviteDe(); grande.entrer(); } }, texte);
      const plein = serveurs.every((s) => choisis.has(s.id));
      puces.replaceChildren(p("Tous", plein, () => serveurs.forEach((s) => (plein ? choisis.delete(s.id) : choisis.add(s.id)))),
        ...serveurs.map((s) => p(s.nom, choisis.has(s.id), () => (choisis.has(s.id) ? choisis.delete(s.id) : choisis.add(s.id)))));
    };
    dessiner();
    corps.replaceChildren(el("header.gs-entete", el("div.gs-titre", el("h2", "Commandes"), el("p.note", "La même commande sur tous les serveurs choisis, en même temps."))), puces, el("div.sv-page.pleine", grande.page));
    grande.inviteDe();
    grande.entrer();
  }

  // ---- Le stockage commun -------------------------------------------------------------
  function partage() {
    vue = { nom: "partage" };
    dessinerMenu();
    onglet = pageCommun();
    corps.replaceChildren(el("header.gs-entete", el("h2", "Stockage commun")), onglet.page);
  }

  // ---- L'IA --------------------------------------------------------------------------
  function ia() {
    vue = { nom: "ia" };
    onglet = null;
    dessinerMenu();
    corps.replaceChildren(el("header.gs-entete", el("div.gs-titre", el("h2", "IA"), el("p.note", "Demande à Claude, ou à une autre IA, de s'occuper de tes serveurs."))), pageIA());
  }

  // ---- Des fichiers lâchés sur la fenêtre --------------------------------------------
  TAURI.event.listen("tauri://drag-enter", () => document.body.classList.toggle("depot", !!onglet?.lacher));
  TAURI.event.listen("tauri://drag-leave", () => document.body.classList.remove("depot"));
  TAURI.event.listen("tauri://drag-drop", (e) => {
    document.body.classList.remove("depot");
    if (e.payload.paths?.length) onglet?.lacher ? onglet.lacher(e.payload.paths) : toast("Ouvre le stockage d'un serveur, ou le stockage commun, pour y ranger des fichiers.");
  });

  async function charger() {
    const v = await api.appeler("serveurs");
    serveurs = v.map((f) => Object.assign(serveurs.find((s) => s.id === f.id) || {}, f));
    for (const id of choisis) if (!v.some((s) => s.id === id)) choisis.delete(id);
  }
  charger().then(tous);
}
