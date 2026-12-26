// GrenPlace : un volet de rayons à gauche (comme le magasin de Windows), la
// recherche, et une fiche par application avec son bouton. Le catalogue vient
// de notre backend ; les applications et leurs logos viennent de Flathub ou
// de Debian, jamais de chez nous.
"use strict";
(function () {
  const { api, el, svg, habiller, aurore, pret, toast } = window.grenos;
  const COULEURS = { "Jeux": "#7c4df0", "Bureautique": "#2563eb", "Création": "#d9488a", "Internet": "#0ea5a3", "Développement": "#f2820c", "Système": "#5a6880", "Intelligence artificielle": "#16a34a", "Musique et vidéo": "#e11d48" };
  const D = {};
  let applications = [];
  let origine = "";
  let rayon = "Tout";
  let filtre = "";
  // null : on ne sait pas encore. [] : tout est à jour. Les confondre ferait
  // écrire « tout est à jour » avant d'avoir regardé.
  let retards = null;
  // LA FILE (26 décembre). Grenofar : « installer plusieurs applis en même
  // temps ». Elle vit dans installer.rs, et non ici : fermer cette fenêtre
  // n'arrête rien. `taches` en est le reflet, par « source:identifiant ».
  let taches = [];
  const zones = new Map(); // slug : la zone du bouton de sa fiche affichée
  const VIVANTE = (t) => t.etat === "attente" || t.etat === "cours";
  const tacheDe = (a) => taches.find((t) => t.source === a.source && t.identifiant === a.identifiant);

  function logo(a) {
    const lettre = (a.nom || "?").trim().slice(0, 1).toUpperCase();
    const tuile = el("span.gp-tuile", { style: `background:${COULEURS[a.rayon] || "var(--accent)"}` }, lettre);
    if (!a.logo) return tuile;
    const img = el("img.gp-logo", { src: a.logo, alt: "", loading: "lazy" });
    img.addEventListener("error", () => img.replaceWith(tuile));
    return img;
  }

  let numero = 0;
  async function poser(a, miseAJour) {
    const cle = `${a.identifiant}-${Date.now()}-${numero += 1}`;
    // Dans la page d'abord : un double clic ne doit pas la demander deux fois.
    const deja = tacheDe(a);
    if (deja && VIVANTE(deja)) return;
    taches = taches.filter((t) => t !== deja);
    taches.push({ cle, nom: a.nom, source: a.source, identifiant: a.identifiant, mise_a_jour: !!miseAJour, etat: "attente", part: 0, texte: "En attente", detail: "", demandee: Date.now() });
    montrerFile(); redessinerZone(a);
    try { await api.appeler("installer", { cle, nom: a.nom, source: a.source, identifiant: a.identifiant, miseAJour: !!miseAJour }); }
    catch (e) { toast(String(e)); await relireFile(); }
  }

  async function relireFile() {
    taches = (await api.appeler("installations").catch(() => null)) || [];
    montrerFile();
    for (const a of applications) if (zones.has(a.slug)) redessinerZone(a);
  }

  // Une ligne d'une installation en cours : on ne refait que son bouton et la
  // file, jamais les 400 fiches (dix fois par seconde, la page ramerait).
  async function suivre(e) {
    const t = taches.find((x) => x.cle === e.cle);
    // Demandée par une autre fenêtre (Jeux) : on relit la file entière.
    if (!t) { if (!e.fin) await relireFile(); return; }
    if (t.etat === "attente" && !e.fin && (e.part != null || e.ligne)) t.etat = "cours";
    if (e.part != null) t.part = e.part;
    if (e.texte) t.texte = e.texte;
    if (e.ligne) t.detail += `${e.ligne}\n`;
    const a = applications.find((x) => x.source === t.source && x.identifiant === t.identifiant);
    if (e.fin) {
      if (t.etat === "attente") taches = taches.filter((x) => x !== t); // retirée
      else t.etat = e.bien ? "fait" : "echec";
      if (a && t.etat !== "attente") {
        a.installe = e.bien ? true : await api.appeler("grenplace_installe", { source: a.source, identifiant: a.identifiant });
        if (e.bien && retards) retards = retards.filter((s) => s !== a.slug);
        compter();
      }
    }
    montrerFile();
    if (a) redessinerZone(a);
  }

  // « Retirer » prend la place d'« Installer » : le second clic d'un double clic
  // retirait ce que le premier venait de demander (vu en machine virtuelle).
  const retirer = (t) => {
    if (Date.now() - (t.demandee || 0) < 900) return null;
    return api.appeler("installation_retirer", { cle: t.cle }).catch((e) => toast(String(e)));
  };
  const ouvrir = (a) => api.appeler("grenplace_ouvrir", { source: a.source, identifiant: a.identifiant }).then(() => toast(`${a.nom} s'ouvre…`)).catch((e) => toast(String(e)));
  const gerer = (a) => api.appeler("grenplace_gerer", { source: a.source, identifiant: a.identifiant }).catch((e) => toast(String(e)));

  // Ce qu'on peut faire de cette application, maintenant.
  function gestes(a) {
    const t = tacheDe(a);
    const b = (texte, genre, f) => el(`button.bouton.petit${genre}`, { onclick: f }, texte);
    if (t && t.etat === "attente") return [el("span.note", "En attente"), b("Retirer", ".discret", () => retirer(t))];
    if (t && t.etat === "cours") return [el("div.gp-avance", el("div.progression", el("i", { style: `width:${Math.max(3, t.part)}%` })), el("small.note", `${t.part} %`))];
    const rate = t && t.etat === "echec" ? el("span.gp-rate", "Échec") : null;
    if (a.installe) {
      const maj = retards && retards.includes(a.slug);
      return [rate, rayon === "Installées" ? b("Gérer", ".discret", () => gerer(a)) : null,
        maj ? b("Mettre à jour", ".principal", () => poser(a, true)) : el("span.gp-installe", svg("coche"), "Installée"),
        b("Ouvrir", "", () => ouvrir(a))].filter(Boolean);
    }
    return [rate, b(rate ? "Réessayer" : "Installer", ".principal", () => poser(a, false))].filter(Boolean);
  }

  function redessinerZone(a) {
    for (const z of [zones.get(a.slug), D.zoneFiche && D.zoneFiche.slug === a.slug ? D.zoneFiche.zone : null]) if (z) z.replaceChildren(...gestes(a));
  }

  // D'où elle vient, dit vrai : un paquet du dépôt de son éditeur n'est pas
  // « un paquet Debian ».
  const provenance = (a) => (a.source === "flatpak" ? "Flathub" : a.editeur_direct ? "directement de son éditeur" : "Debian");

  function fiche(a) {
    const zone = el("div.gp-gestes", gestes(a));
    zones.set(a.slug, zone);
    return el("article.gp-fiche.carte.verre",
      el("button.gp-corps", { onclick: () => detailler(a), "aria-haspopup": "dialog" }, logo(a),
        el("span.gp-texte", el("strong", a.nom), el("span.gp-description", a.description || ""),
          el("small.etiquette", [a.rayon, provenance(a), a.editeur].filter(Boolean).join(" · ")))),
      zone);
  }

  // ---- La fiche complète : captures, taille, permissions (26 décembre) ----
  // Lue chez Flathub (ou dans apt) quand on l'ouvre, jamais avant.
  function detailler(a) {
    const corps = el("div.gp-details", el("p.note", a.source === "flatpak" ? "Lecture de la fiche chez Flathub…" : "Lecture de la fiche…"));
    const zone = el("div.gp-gestes", gestes(a));
    const fond = el("div.cx-fond");
    const avant = document.activeElement;
    const fermer = () => { fond.remove(); document.removeEventListener("keydown", touche); D.zoneFiche = null; if (avant && avant.focus) avant.focus(); };
    const touche = (e) => { if (e.key === "Escape") fermer(); };
    const x = el("button.bouton.petit.discret", { onclick: fermer }, "Fermer");
    fond.append(el("div.cx-dialogue.carte.gp-grande", { role: "dialog", "aria-label": a.nom },
      el("header.gp-haut", logo(a), el("div.gp-texte", el("h2", a.nom), el("span.gp-description", a.description || ""),
        el("small.etiquette", [a.editeur, provenance(a)].filter(Boolean).join(" · "))), zone, x), corps));
    fond.addEventListener("click", (e) => { if (e.target === fond) fermer(); });
    document.addEventListener("keydown", touche);
    document.body.append(fond);
    D.zoneFiche = { slug: a.slug, zone };
    x.focus();
    api.appeler("grenplace_details", { source: a.source, identifiant: a.identifiant })
      .then((d) => corps.replaceChildren(...contenu(a, d || {})))
      .catch((e) => corps.replaceChildren(el("p.note", String(e))));
  }

  function contenu(a, d) {
    if (d.souci) return [el("p.note", d.souci)];
    const captures = (d.captures || []).map((c) => {
      const img = el("img", { src: c.petite, alt: `Capture de ${a.nom}`, loading: "lazy" });
      const b = el("button.gp-capture", { title: "Agrandir", onclick: () => {
        const grand = b.classList.toggle("grande");
        img.src = grand ? c.grande : c.petite;
        if (grand) b.scrollIntoView({ block: "nearest", inline: "center" });
      } }, img);
      img.addEventListener("error", () => b.remove());
      return b;
    });
    const fait = (nom, valeur) => (valeur ? el("div.gp-fait", el("small.etiquette", nom), el("span", valeur)) : null);
    const perms = d.permissions;
    return [
      d.abandonnee ? el("p.gp-alerte", "Cette application n'est plus suivie par son éditeur : elle ne reçoit plus de correctifs.") : null,
      captures.length ? el("div.gp-captures", captures) : null,
      d.description ? el("p.gp-long", d.description) : el("p.note", "Pas de description plus longue pour celle-ci."),
      el("div.gp-faits", fait("Version", d.version), fait("À télécharger", d.telecharger), fait("Place sur le disque", d.place),
        fait("Vient de", provenance(a)), a.source === "flatpak" ? fait("Éditeur", d.verifie ? "vérifié par Flathub" : "non vérifié par Flathub") : null,
        fait("Licence", d.licence_libre == null ? null : d.licence_libre ? "libre" : "propriétaire"), fait("Site", d.site)),
      el("h3", "Ce qu'elle peut toucher"),
      a.source === "apt" ? el("p.note", "C'est un paquet du système : elle peut faire tout ce que ton compte peut faire, comme un programme ordinaire sous Windows.")
        : perms == null ? el("p.note", "Flathub ne le dit pas pour celle-ci.")
        : perms.length ? el("ul.gp-permissions", perms.map((p) => el(p.large ? "li.large" : "li", p.texte)))
        : el("p.note", "Rien de particulier : elle reste dans son bac à sable."),
    ].filter(Boolean);
  }

  // ---- La file, en bas de la page ----
  function montrerFile() {
    const enCours = taches.find((t) => t.etat === "cours") || taches.find((t) => t.etat === "attente");
    const attente = taches.filter((t) => t.etat === "attente" && t !== enCours).length;
    const rates = taches.filter((t) => t.etat === "echec").length;
    const faits = taches.filter((t) => t.etat === "fait").length;
    D.file.hidden = !taches.length;
    if (!taches.length) return;
    const pluriel = (n) => (n > 1 ? "s" : "");
    D.filePhrase.textContent = enCours
      ? `${enCours.mise_a_jour ? "Mise à jour" : "Installation"} de ${enCours.nom}${attente ? ` · ${attente} en attente` : ""}`
      : [faits ? `${faits} terminée${pluriel(faits)}` : "", rates ? `${rates} en échec` : ""].filter(Boolean).join(" · ");
    D.fileBarre.parentNode.hidden = !enCours;
    D.fileBarre.style.width = `${enCours ? Math.max(2, enCours.part) : 100}%`;
    D.fileRanger.hidden = !!enCours;
    if (D.fileListe.hidden) return;
    // Un détail ouvert le reste quand la ligne se redessine.
    const ouverts = new Set([...D.fileListe.querySelectorAll("details[open]")].map((n) => n.dataset.cle));
    D.fileListe.replaceChildren(...taches.map((t) => {
      const etat = { attente: "en attente", cours: `${t.part} %`, fait: "terminée", echec: "échec" }[t.etat];
      const detail = t.detail && t.etat !== "attente" ? el("details", { "data-cle": t.cle, open: ouverts.has(t.cle) }, el("summary", "Voir le détail"), el("pre.journal", t.detail)) : null;
      return el("li", el("div.gp-file-ligne", el("strong", t.nom), el(`span.note${t.etat === "echec" ? ".gp-rate" : ""}`, etat),
        t.etat === "attente" ? el("button.bouton.petit.discret", { onclick: () => retirer(t) }, "Retirer") : null),
        t.etat === "cours" || t.etat === "echec" || (t.etat === "fait" && !/Il est dans le menu|est à jour/.test(t.texte)) ? el("small.note", t.texte) : null, detail);
    }));
    for (const j of D.fileListe.querySelectorAll("details[open] pre")) j.scrollTop = j.scrollHeight;
  }

  function pageFile() {
    D.filePhrase = el("strong");
    D.fileBarre = el("i", { style: "width:2%" });
    D.fileListe = el("ul.gp-file-liste", { hidden: true });
    const voir = el("button.bouton.petit.discret", { "aria-expanded": "false", onclick: () => {
      D.fileListe.hidden = !D.fileListe.hidden;
      voir.textContent = D.fileListe.hidden ? "Voir la file" : "Replier";
      voir.setAttribute("aria-expanded", String(!D.fileListe.hidden));
      montrerFile();
    } }, "Voir la file");
    D.fileRanger = el("button.bouton.petit.discret", { hidden: true, onclick: async () => { await api.appeler("installations_ranger"); await relireFile(); } }, "Ranger");
    D.file = el("section.gp-file.carte.verre", { hidden: true, "aria-label": "Installations" },
      el("div.gp-file-tete", D.filePhrase, el("div.gp-gestes", voir, D.fileRanger)), el("div.progression", D.fileBarre), D.fileListe);
    return D.file;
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

  // Les pastilles du volet : combien d'installées, combien à mettre à jour.
  function compter() {
    D.compteur.textContent = retards && retards.length ? String(retards.length) : "";
    if (D.installees) D.installees.textContent = String(applications.filter((a) => a.installe).length || "");
  }

  function remplir() {
    zones.clear();
    D.sous.textContent = `${applications.length} applications · catalogue ${origine} · elles viennent de Flathub, de Debian ou de leur éditeur`;
    for (const b of D.volet.querySelectorAll("button")) b.classList.toggle("actif", b.dataset.rayon === rayon);
    compter();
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
          ...trouver(liste).map(fiche));
      }
      return;
    }
    const dedans = (a) => rayon === "Tout" || (rayon === "Installées" ? a.installe : a.rayon === rayon);
    let montrees = trouver(applications.filter(dedans));
    // Rien dans ce rayon : peut-être dans un autre.
    if (!montrees.length && filtre) montrees = trouver(applications);
    D.liste.replaceChildren(...(montrees.length
      ? montrees.map(fiche)
      : [el("p.carte.verre.note", applications.length ? (rayon === "Installées" && !filtre ? "Rien d'installé depuis GrenPlace pour l'instant." : "Rien ne correspond.") : "Le catalogue n'a pas pu être lu.")]));
  }

  // SEULEMENT celles-là : `flatpak update -y` toucherait aussi ce qui ne
  // vient pas de notre catalogue, sans le dire. Toutes dans la file d'un coup :
  // avant, il fallait fermer une fenêtre après chacune.
  function toutMettreAJour() {
    for (const slug of [...(retards || [])]) {
      const a = applications.find((x) => x.slug === slug);
      if (a) poser(a, true);
    }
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
    D.installees = el("span.gp-nombre");
    D.volet.replaceChildren(...rayons.map((r) => bouton(r, r === "Tout" ? "Accueil" : r)), el("hr"),
      el("button", { "data-rayon": "Installées", onclick: () => { rayon = "Installées"; remplir(); } }, "Installées", D.installees),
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
        recherche, D.liste, pageFile())));
    api.ecouter("installation", suivre);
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
    await relireFile();
    recherche.focus();
    chercherRetards();
  })();
})();
