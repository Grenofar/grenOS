// « Être un serveur » : ce PC se laisse gérer par un autre.
"use strict";

function pageHote({ windows, admin }) {
  const corps = el("main.ho");
  document.body.append(el("header.tete.ho-tete", el("div.logo", svg("serveur")), el("div.pousse", el("h1", "Être un serveur"), el("p.note", "Ce PC se gère depuis un autre, avec GrenServeurs.")), bouton("Gérer des serveurs", "grille", () => devenir("gerer"), ".petit")), corps);
  let etat = null;
  let attente = null; // { code } pendant qu'on attend un PC

  // Windows : la fenêtre se rouvre avec les droits d'administrateur.
  const droits = async () => {
    if (admin) return true;
    try { await api.appeler("hote_admin"); } catch (e) { toast(e, true); }
    return false;
  };
  const agir = async (b, action, nom) => {
    if (!await droits()) return;
    const e = await occupe(b, () => api.appeler("hote_agir", { action, nom }));
    if (e) { etat = e; dessiner(); }
  };
  const relier = async () => {
    if (!await droits()) return;
    attente = {};
    dessiner();
    api.appeler("hote_relier");
  };
  api.ecouter("hote", async (m) => {
    if (m.prepare != null) { if (attente) attente = { prepare: m.prepare }; }
    else if (m.code) { if (attente) attente = { code: m.code }; }
    else {
      if (m.relie) toast(`C'est relié : « ${m.relie} » gère maintenant ce PC.`);
      else if (m.erreur && attente) toast(m.erreur, true);
      attente = null;
      etat = await api.appeler("hote_etat");
    }
    dessiner();
  });

  function dessiner() {
    const inter = el("button.interrupteur", { role: "switch", "aria-checked": String(etat.actif), "aria-label": "Ce PC est un serveur" });
    inter.onclick = async () => {
      if (!etat.actif) { relier(); return; }
      if (await confirmer("Ne plus être un serveur ?", "Plus aucun PC ne pourra gérer celui-ci. Tes fichiers et tes applications ne bougent pas.", "Arrêter")) agir(inter, "desactiver");
    };
    inter.disabled = !!attente;
    corps.replaceChildren(...[
      el("section.carte.ho-ligne", el("div", el("b", etat.actif ? "Ce PC est un serveur" : "Ce PC n'est pas un serveur"),
        el("p.note", etat.actif ? `« ${etat.nom} », à l'adresse ${etat.adresses.join(" ou ") || "inconnue"}.${windows ? "" : " Rien ne tourne tant que personne n'est connecté."}${etat.passage ? " Il est derrière un mesh : ton réseau principal et les autres mesh de la maison peuvent aussi le joindre." : ""}` : "Allume l'interrupteur : un code s'affiche, à taper dans GrenServeurs sur l'autre PC.")), inter),
      attente ? el("section.carte.ho-code", ...(attente.code ? [
        el("p.sous", "Sur l'autre PC, ouvre GrenServeurs, « Ajouter un serveur », et tape :"),
        el("div.ho-grand", { "aria-live": "polite" }, attente.code),
        el("p.note", `Il est valable dix minutes, pour un seul PC.${etat.adresses[0] ? ` S'il ne trouve pas celui-ci, donne-lui aussi l'adresse ${etat.adresses[0]}.` : ""}`),
      ] : attente.prepare != null ? [
        el("p.sous", "Windows installe son serveur SSH. Ça n'arrive que la première fois, et ça peut prendre cinq minutes : laisse la fenêtre ouverte."),
        el("div.progression", { role: "progressbar", "aria-valuenow": String(attente.prepare) }, el("i", { style: `width:${Math.max(3, attente.prepare)}%` })),
        el("p.note", `${attente.prepare} %`),
      ] : [el("p.sous", windows ? "Windows prépare ce PC. Un instant." : "Ton mot de passe est demandé pour ouvrir ce PC à un autre.")]),
      bouton("Annuler", null, () => { attente = null; api.appeler("hote_annuler"); dessiner(); }, ".discret")) : null,
      etat.ancien && !attente ? el("section.carte.ho-ligne", el("div", el("b", "Ce serveur a encore l'ancien programme"), el("p.note", "Mets-le à jour : les PC déjà reliés le restent.")), bouton("Mettre à jour", "maj", (e) => agir(e.currentTarget, "maj"), ".petit.principal")) : null,
      etat.actif && !attente ? el("section.carte", el("div.ho-ligne", el("b", "Les PC qui le gèrent"), bouton("Relier un PC", "plus", relier, ".petit.principal")),
        !etat.pc ? el("p.note", "Seul un administrateur peut les voir : ", el("button.lien", { onclick: droits }, "continuer en administrateur"), ".") : etat.pc.length ? el("div.lignes", etat.pc.map((n) => {
          const b = outil(`Oublier ${n}`, "poubelle", async () => { if (await confirmer(`Oublier « ${n} » ?`, "Ce PC-là ne pourra plus gérer celui-ci.", "Oublier")) agir(b, "oublier", n); });
          return el("div.ligne", el("span.icone", svg("ordinateur")), el("span.nom", n), el("span.valeur", b));
        })) : el("p.note", "Aucun pour l'instant.")) : null,
      el("section.carte.ho-savoir", svg("bouclier"), el("p.note", "Un PC relié a tous les droits sur celui-ci : ne relie que les tiens. Il entre avec sa clé, jamais avec un mot de passe, et seulement ",
        windows ? "depuis ton réseau, sauf si tu avais déjà réglé le serveur SSH de Windows toi-même." : "sur le port 47822.", ` Ce qu'il range ici va dans ${etat.stockage}.`)),
    ].filter(Boolean));
  }
  api.appeler("hote_etat").then(async (e) => {
    etat = e;
    dessiner();
    // Déjà en administrateur : rien de plus à demander.
    if (admin && etat.ancien) { etat = await api.appeler("hote_agir", { action: "maj" }); dessiner(); }
  }).catch((e) => toast(e, true));
}
