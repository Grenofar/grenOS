// GrenPlace : un volet de rayons à gauche (comme le magasin de Windows), la
// recherche, et une fiche par application avec son bouton. Le catalogue vient
// de notre backend ; les applications et leurs logos viennent de Flathub ou
// de Debian, jamais de chez nous.
"use strict";
(function () {
  const { api, el, svg, habiller, aurore, pret, installer } = window.grenos;
  const COULEURS = { "Jeux": "#7c4df0", "Bureautique": "#2563eb", "Création": "#d9488a", "Internet": "#0ea5a3", "Développement": "#f2820c", "Système": "#5a6880", "Intelligence artificielle": "#16a34a", "Musique et vidéo": "#e11d48" };
  const D = {};
  let applications = [];
  let origine = "";
  let rayon = "Tout";
  let filtre = "";
  // null : on ne sait pas encore. [] : tout est à jour. Les confondre ferait
  // écrire « tout est à jour » avant d'avoir regardé.
  let retards = null;

  function logo(a) {
    const lettre = (a.nom || "?").trim().slice(0, 1).toUpperCase();
    const tuile = el("span.gp-tuile", { style: `background:${COULEURS[a.rayon] || "var(--accent)"}` }, lettre);
    if (!a.logo) return tuile;
    const img = el("img.gp-logo", { src: a.logo, alt: "", loading: "lazy" });
    img.addEventListener("error", () => img.replaceWith(tuile));
    return img;
  }

  async function poser(a, miseAJour) {
    const fait = await installer({ nom: a.nom, source: a.source, identifiant: a.identifiant, miseAJour });
    if (fait) {
      a.installe = true;
      if (miseAJour && retards) retards = retards.filter((s) => s !== a.slug);
    } else {
      a.installe = await api.appeler("grenplace_installe", { source: a.source, identifiant: a.identifiant });
    }
    remplir();
  }

  function fiche(a, miseAJour) {
    const depuis = a.source === "apt" ? "paquet Debian" : "Flatpak, depuis Flathub";
    let action;
    if (miseAJour) action = el("button.bouton.principal.petit", { onclick: () => poser(a, true) }, "Mettre à jour");
    else if (a.installe) action = el("span.gp-installe", svg("coche"), "Installé");
    else action = el("button.bouton.principal.petit", { onclick: () => poser(a, false) }, "Installer");
    return el("article.gp-fiche.carte.verre", logo(a),
      el("div.gp-texte", el("strong", a.nom), el("p", a.description || ""),
        el("small.etiquette", [a.rayon, depuis, a.editeur].filter(Boolean).join(" · "))),
      action);
  }

  // LA RECHERCHE PARDONNE (22 décembre). Grenofar : « quand on recherche
  // serveer ou grenserver, ça affiche GrenServeurs ». Elle ne trouvait que le
  // texte exact. Les mêmes règles que `grenget chercher` (linux/outils).
  const simple = (t) => (t || "").toLowerCase().normalize("NFD").replace(/[\u0300-\u036f\s_-]/g, "").replace(/œ/g, "oe");
  const mots = (t) => (t || "").split(/[^\p{L}\p{N}]+/u).map(simple).filter((m) => m.length > 3);

  // Le mot cherché ouvre-t-il ce texte (ou s'y trouve-t-il, `partout`), à une
  // faute près (deux s'il est long) ? Une faute : une lettre de trop, oubliée,
  // changée, ou deux lettres inversées.
  function presque(cherche, texte, partout) {
    const permis = cherche.length >= 10 ? 2 : 1;
    const l = [Array.from({ length: texte.length + 1 }, (_, i) => (partout ? 0 : i))];
    for (let i = 1; i <= cherche.length; i++) {
      l[i] = [i];
      for (let j = 1; j <= texte.length; j++) {
        l[i][j] = Math.min(l[i - 1][j] + 1, l[i][j - 1] + 1, l[i - 1][j - 1] + (cherche[i - 1] !== texte[j - 1]));
        if (i > 1 && j > 1 && cherche[i - 1] === texte[j - 2] && cherche[i - 2] === texte[j - 1]) l[i][j] = Math.min(l[i][j], l[i - 2][j - 2] + 1);
      }
      if (Math.min(...l[i]) > permis) return false;
    }
    return Math.min(...l[cherche.length]) <= permis;
  }

  // 0 : c'est dans son nom. 1 : sa description en parle. 2 : presque son nom.
  // 3 : presque sa description. null : rien à voir. Sous cinq lettres, une
  // faute changerait tout.
  function rang(a) {
    if (!filtre) return 0;
    if ([a.nom, a.slug].some((t) => simple(t).includes(filtre))) return 0;
    if ([a.description, a.rayon, a.editeur].some((t) => simple(t).includes(filtre))) return 1;
    if (filtre.length < 5) return null;
    if (presque(filtre, simple(a.nom), true)) return 2;
    return mots(a.description).some((m) => presque(filtre, m)) ? 3 : null;
  }

  function trouver(liste) {
    return liste.map((a) => [rang(a), a]).filter(([r]) => r != null).sort((x, y) => x[0] - y[0]).map(([, a]) => a);
  }

  function remplir() {
    D.sous.textContent = `${applications.length} applications · catalogue ${origine} · rien n'est stocké chez nous, tout vient de Flathub ou de Debian`;
    for (const b of D.volet.querySelectorAll("button")) b.classList.toggle("actif", b.dataset.rayon === rayon);
    D.compteur.textContent = retards && retards.length ? String(retards.length) : "";
    if (rayon === "Mises à jour") {
      if (retards == null) {
        D.liste.replaceChildren(el("p.carte.verre.note", "Lecture… On demande à Flathub et à Debian ce qui a changé depuis la dernière fois."));
      } else if (!retards.length) {
        D.liste.replaceChildren(el("p.carte.verre.note", "Tout est à jour. Les applications installées sont à leur dernière version."));
      } else {
        const liste = applications.filter((a) => retards.includes(a.slug));
        D.liste.replaceChildren(
          el("div.gp-tete-maj.carte.verre", el("strong", `${liste.length} application${liste.length > 1 ? "s" : ""} à mettre à jour`),
            el("button.bouton.principal.petit", { onclick: toutMettreAJour }, "Tout mettre à jour")),
          ...trouver(liste).map((a) => fiche(a, true)));
      }
      return;
    }
    let montrees = trouver(applications.filter((a) => rayon === "Tout" || a.rayon === rayon));
    // Rien dans ce rayon : peut-être dans un autre.
    if (!montrees.length && filtre) montrees = trouver(applications);
    D.liste.replaceChildren(...(montrees.length
      ? montrees.map((a) => fiche(a, false))
      : [el("p.carte.verre.note", applications.length ? "Rien ne correspond." : "Le catalogue n'a pas pu être lu.")]));
  }

  // Une par une, et SEULEMENT celles-là : `flatpak update -y` toucherait aussi
  // ce qui ne vient pas de notre catalogue, sans le dire.
  async function toutMettreAJour() {
    for (const slug of [...(retards || [])]) {
      const a = applications.find((x) => x.slug === slug);
      if (a) await poser(a, true);
    }
    chercherRetards();
  }

  async function chercherRetards() {
    retards = null;
    remplir();
    const installees = applications.filter((a) => a.installe);
    try { retards = await api.appeler("grenplace_retards", { applications: installees }); }
    catch (e) { retards = []; }
    remplir();
  }

  function volet() {
    const rayons = ["Tout", ...new Set(applications.map((a) => a.rayon).filter(Boolean))];
    const bouton = (nom, texte) => el("button", { "data-rayon": nom, onclick: () => { rayon = nom; remplir(); } }, texte);
    D.compteur = el("span.gp-pastille");
    D.volet.replaceChildren(...rayons.map((r) => bouton(r, r === "Tout" ? "Accueil" : r)), el("hr"),
      el("button", { "data-rayon": "Mises à jour", onclick: () => { rayon = "Mises à jour"; remplir(); } }, "Mises à jour", D.compteur));
  }

  (async function () {
    habiller(await api.appeler("apparence"));
    document.body.append(aurore());
    D.sous = el("small.note", "Chargement du catalogue…");
    D.volet = el("nav.gp-volet.carte.verre");
    D.compteur = el("span");
    D.liste = el("div.gp-liste");
    const recherche = el("input.champ.gp-recherche", { type: "search", placeholder: "Chercher une application" });
    recherche.addEventListener("input", () => { filtre = simple(recherche.value); remplir(); });
    document.body.append(el("div.page-grenplace", D.volet,
      el("main.gp-colonne",
        el("header.tete", el("div.logo", svg("paquet")), el("div", el("h1", "GrenPlace"), D.sous)),
        recherche, D.liste)));
    pret();
    try {
      const v = await api.appeler("grenplace_catalogue");
      applications = (v && v.applications) || [];
      origine = (v && v.origine) || "introuvable";
    } catch (e) {
      origine = "introuvable";
    }
    volet();
    remplir();
    recherche.focus();
    chercherRetards();
  })();
})();
