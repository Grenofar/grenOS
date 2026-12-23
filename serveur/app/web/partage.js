// « Stockage commun » : un seul stockage sur plusieurs serveurs. Ce PC installe
// Garage sur chacun, les réunit, et les commande. N'importe lequel rend ensuite
// n'importe quel fichier.
"use strict";

const GO = 1e9;

// Le travail raconté serveur par serveur. Rend vrai si tout s'est bien passé.
function travailCommun(titre, args) {
  return new Promise((ok) => {
    let bien = false;
    const lignes = el("div.lignes"), par = new Map();
    const phrase = el("p.note", "Garde cette fenêtre ouverte.");
    const barre = el("div.progression.cherche", el("i"));
    const fin = bouton("Fermer", null, () => d.fermer());
    fin.disabled = true;
    const d = dialogue(titre, lignes, barre, phrase, el("div.cx-boutons", fin));
    d.fermer.bloque = true;
    d.fermer.apres = () => ok(bien);
    const cle = flux((m) => {
      if (!par.has(m.nom)) { par.set(m.nom, el("span.valeur")); lignes.append(el("div.ligne", el("span.icone", svg(m.nom ? "serveur" : "reseau")), el("span.nom", m.nom || "Ensemble"), par.get(m.nom))); }
      par.get(m.nom).textContent = m.texte;
    });
    api.appeler("commun_agir", { serveurs: [], copies: 0, noeud: "", ...args, cle }).then(() => { bien = true; phrase.textContent = "C'est fait."; }, (e) => { phrase.textContent = String(e); phrase.className = "erreur"; }).finally(() => {
      FLUX.delete(cle);
      barre.classList.remove("cherche");
      barre.firstChild.style.width = bien ? "100%" : "0";
      d.fermer.bloque = false;
      fin.disabled = false;
      fin.focus();
    });
  });
}

async function montrerOu(nom, chemin) {
  const z = el("div.lignes", el("p.note", "Un instant…"));
  dialogue(`Où est « ${nom} » ?`, z);
  try {
    const v = await api.appeler("commun_ou", { chemin });
    z.replaceChildren(el("p.note", v.morceaux ? `Il est découpé en ${v.morceaux} morceau${v.morceaux > 1 ? "x" : ""}. N'importe quel serveur sait le rendre en entier.` : "Il est si petit qu'il est rangé avec la liste des fichiers, en plusieurs copies."),
      ...(v.morceaux ? v.sur.map((s) => el("div.ligne", el("span.icone", svg("serveur")), el("span.nom", s.nom), el("span.valeur", s.morceaux == null ? "ne répond pas" : `${s.morceaux} sur ${v.morceaux}`))) : []));
  } catch (e) { z.replaceChildren(el("p.erreur", String(e))); }
}

function pageCommun() {
  const page = el("div.sv-colonne");
  let vue = null, minuteur = null, fichiers = null;
  const relire = async (tout = true) => {
    clearTimeout(minuteur);
    try { vue = await api.appeler("commun_vue"); } catch (e) { toast(e, true); return; }
    if (!page.isConnected) return;
    if (vue.commun) reuni(tout); else creation();
    // Tant que des morceaux déménagent, on suit.
    if (vue.commun) minuteur = setTimeout(() => page.isConnected && !document.hidden && relire(false), 8000);
  };

  // Un serveur à choisir, et la place qu'il donne.
  function choix(s, coche, change) {
    const c = el("input", { type: "checkbox", "aria-label": s.nom, disabled: !s.possible || s.membre });
    c.checked = coche && s.possible;
    const libre = Math.floor((s.libre || 0) / GO);
    const place = el("input.champ.pa-place", { type: "number", min: 1, max: libre, value: Math.max(1, Math.floor(libre / 2)), "aria-label": `Place donnée par ${s.nom}, en Go` });
    const adresse = el("select.champ.pa-adresse", { "aria-label": `Adresse de ${s.nom}` }, (s.adresses || []).map((a) => el("option", { value: a }, a)));
    c.addEventListener("change", change);
    const n = el("label.ligne.pa-choix", c, el("div.sv-nom", el("span.nom", s.nom), el("div.detail", s.possible ? `${libre} Go de libre` : s.raison)),
      s.possible && el("span.valeur.sv-gestes", (s.adresses || []).length > 1 && adresse, place, "Go"));
    return { n, s, choisi: () => c.checked, voulu: () => ({ id: s.id, place: Number(place.value) * GO, adresse: (s.adresses || []).length > 1 ? adresse.value : null }) };
  }

  function creation() {
    fichiers = null;
    const possibles = vue.serveurs.filter((s) => s.possible);
    let copies = Math.min(2, possibles.length);
    const tuiles = el("div.choix", { role: "radiogroup", "aria-label": "Nombre de copies" });
    const creer = bouton("Créer le stockage commun", "reunir", async () => {
      const v = lignes.filter((l) => l.choisi()).map((l) => l.voulu());
      if (await travailCommun("Créer le stockage commun", { action: "creer", serveurs: v, copies })) toast("Le stockage commun est prêt.");
      relire();
    }, ".principal");
    const change = () => {
      const n = lignes.filter((l) => l.choisi()).length;
      copies = Math.min(copies, Math.max(1, n));
      creer.disabled = n < 2;
      tuiles.replaceChildren(...[[2, "Deux copies", "Un serveur peut tomber : tu lis toujours tout."], [3, "Trois copies", "Un serveur peut tomber : tu lis et tu écris encore."], [1, "Une seule", "Toute la place, mais un serveur perdu, ce sont des fichiers perdus."]].map(([k, nom, texte]) =>
        el("button.tuile", { role: "radio", "aria-checked": String(copies === k), disabled: k > n, onclick: () => { copies = k; change(); } }, el("span", el("b", nom), el("small", texte)), el("span.coche", svg("coche")))));
    };
    const lignes = vue.serveurs.map((s) => choix(s, true, () => change()));
    change();
    page.replaceChildren(
      el("section.carte.ia-bloc", el("h3", "Un seul stockage, sur plusieurs serveurs"),
        el("p.sous", "Tu ranges un fichier, il est découpé et copié sur plusieurs serveurs. Tes programmes le demandent à n'importe lequel : s'il ne l'a pas, il va le chercher chez les autres."),
        el("p.note", "Ce PC installe tout, sur chaque serveur que tu choisis. Environ 30 Mo de mémoire chacun.")),
      vue.serveurs.length ? el("section.carte.ia-bloc", el("h3", "Avec quels serveurs, et combien de place ?"), el("div.lignes", lignes.map((l) => l.n)),
        possibles.length < 2 && el("p.erreur", "Il faut au moins deux serveurs allumés qui peuvent en faire partie.")) : el("p.note", "Relie d'abord tes serveurs, avec « Ajouter un serveur »."),
      el("section.carte.ia-bloc", el("h3", "Combien de copies de chaque fichier ?"), tuiles, el("p.note", "On ne peut plus le changer ensuite.")),
      el("div.cx-boutons", creer));
  }

  function reuni(tout) {
    const c = vue.commun, reste = c.serveurs.reduce((n, s) => n + (s.reste || 0), 0);
    const morts = c.serveurs.filter((s) => !s.vivant && !s.part);
    const [mot, texte] = c.sante.etat === "healthy" ? ["ok", reste || c.demenage ? "Tout marche. Des morceaux se répartissent encore entre les serveurs." : "Tout marche."]
      : c.sante.etat === "degraded" ? ["alerte", `${morts.map((s) => s.nom).join(" et ")} ne répond pas. Tu lis et tu écris encore.`]
        : ["danger", `${morts.map((s) => s.nom).join(" et ") || "Un serveur"} ne répond pas. Tu peux encore lire ce qui a une copie ailleurs, mais plus écrire. Rallume-le, ou retire-le.`];
    const tete = el("section.carte.ia-bloc", el("div.ia-tete", el("h3", "Les serveurs"), el(`span.badge.${mot}`, `${c.copies} copie${c.copies > 1 ? "s" : ""} ${c.fichiers == null ? "" : ` · ${taille(c.octets || 0)} · ${c.fichiers} fichier${c.fichiers > 1 ? "s" : ""}`}`)), el("p.note", texte),
      el("div.lignes", c.serveurs.map((s) => el("div.ligne", el(`span.point${s.vivant ? ".vert" : ".rouge"}`), el("div.sv-nom", el("span.nom", s.nom), el("div.detail", s.part ? (s.vivant ? "s'en va, et rend ses fichiers aux autres" : "s'en va, mais ne répond plus") : `donne ${taille(s.capacite || 0)}${s.vivant ? "" : " · ne répond pas"}`)),
        el("span.valeur.sv-gestes", !(s.part && s.vivant) && outil(`Retirer ${s.nom}`, "poubelle", () => sortir(s)))))),
      el("div.cx-boutons", bouton("Ajouter un serveur", "plus", entrer, ".petit"), bouton("Tout défaire", null, defaire, ".petit.discret")));
    if (!tout && fichiers) { page.firstChild.replaceWith(tete); return; }
    const s = { id: c.entree, nom: "stockage commun" };
    fichiers = ongletStockage(s, true);
    page.replaceChildren(tete, el("h3", "Les fichiers"), fichiers.page, programmes(c));
  }

  async function entrer() {
    const v = vue.serveurs.filter((s) => !s.membre);
    if (!v.length) { toast("Tous tes serveurs en font déjà partie."); return; }
    const lignes = v.map((s) => choix(s, false, () => { b.disabled = !lignes.some((l) => l.choisi()); }));
    const b = bouton("Ajouter", null, async () => {
      d.fermer();
      for (const l of lignes.filter((x) => x.choisi())) if (!await travailCommun(`Ajouter ${l.s.nom}`, { action: "ajouter", serveurs: [l.voulu()] })) break;
      relire();
    }, ".principal");
    b.disabled = true;
    const d = dialogue("Ajouter un serveur au stockage commun", el("div.lignes", lignes.map((l) => l.n)), el("div.cx-boutons", bouton("Annuler", null, () => d.fermer(), ".discret"), b));
    d.boite.classList.add("large");
  }
  async function sortir(s) {
    if (!await confirmer(`Retirer « ${s.nom} » du stockage commun ?`, s.vivant ? "Il rend d'abord ses morceaux aux autres : ça prend quelques minutes, plus s'il y en a beaucoup. Aucun fichier n'est perdu." : "Il ne répond pas : les autres refont les copies qui manquent, à partir de celles qu'ils ont.", "Retirer")) return;
    await travailCommun(`Retirer ${s.nom}`, { action: "retirer", noeud: s.id });
    relire();
  }
  async function defaire() {
    const mot = await saisir("Défaire le stockage commun ?", "", "Tout effacer", `Tous ses fichiers${vue.commun.fichiers == null ? "" : ` (${vue.commun.fichiers})`} seront effacés de tous les serveurs, sans retour possible. Pour confirmer, écris EFFACER.`);
    if (mot !== "EFFACER") { if (mot) toast("Rien n'a été effacé."); return; }
    await travailCommun("Défaire le stockage commun", { action: "defaire" });
    relire();
  }

  // ---- Pour les programmes de la personne : une clé, une adresse, un exemple ----
  function programmes(c) {
    const zone = el("div.lignes", el("p.note", "Un instant…"));
    const demander = (action, args = {}) => api.appeler("demander", { id: c.entree, op: "commun", args: { action, ...args } });
    const lire = async () => {
      let k;
      try { k = await demander("cles"); } catch (e) { zone.replaceChildren(el("p.note", String(e))); return; }
      zone.replaceChildren(...(k.length ? k.map((x) => el("div.ligne", el("span.icone", svg("cle")), el("div.sv-nom", el("span.nom", x.nom), el("div.detail", x.ecrire ? "lit et écrit" : "lit seulement")),
        el("span.valeur.sv-gestes", bouton("Voir", null, () => montrer(x), ".petit"), outil(`Supprimer la clé ${x.nom}`, "poubelle", async () => {
          if (!await confirmer(`Supprimer la clé « ${x.nom} » ?`, "Le programme qui s'en sert n'aura plus accès aux fichiers.", "Supprimer")) return;
          try { await demander("cle_effacer", { acces: x.acces }); } catch (e) { toast(e, true); }
          lire();
        })))) : [el("p.note", "Aucune clé pour l'instant.")]));
    };
    const montrer = (x) => {
      const url = c.portes[0]?.url;
      const code = `import { S3Client, PutObjectCommand, GetObjectCommand } from "@aws-sdk/client-s3";\n\n// N'importe lequel de tes serveurs :\n// ${c.portes.map((p) => p.url).join("\n// ")}\nconst stockage = new S3Client({\n  endpoint: "${url}",\n  region: "garage",\n  forcePathStyle: true,\n  credentials: {\n    accessKeyId: "${x.acces}",\n    secretAccessKey: "${x.secret}",\n  },\n});\n\n${x.ecrire ? `await stockage.send(new PutObjectCommand({ Bucket: "commun", Key: "photos/lea.jpg", Body: photo }));\n` : ""}const { Body } = await stockage.send(new GetObjectCommand({ Bucket: "commun", Key: "photos/lea.jpg" }));`;
      const ligne = (nom, v) => el("div.ligne", el("span.nom", nom), el("span.valeur.sv-gestes", el("code", v), outil(`Copier : ${nom}`, "copier", () => copier(v))));
      dialogue(`La clé « ${x.nom} »`, el("div.lignes", c.portes.map((p) => ligne(`Adresse (${p.nom})`, p.url)), ligne("Clé d'accès", x.acces), ligne("Secret", x.secret), ligne("Seau", "commun"), ligne("Région", "garage")),
        el("div.ia-tete", el("b", "Un exemple en JavaScript"), bouton("Copier", "copier", () => copier(code), ".petit")), el("pre.ia-json.pa-code", code),
        el("p.note", "Le secret donne accès à tous les fichiers : garde-le dans ton serveur, jamais dans une page web.")).boite.classList.add("large");
    };
    const neuve = async (ecrire) => {
      const nom = await saisir(ecrire ? "Une clé pour lire et écrire" : "Une clé pour lire seulement", "", "Créer", "Le nom du programme qui s'en servira.");
      if (!nom) return;
      try { montrer(await demander("cle_creer", { nom, ecrire })); } catch (e) { toast(e, true); }
      lire();
    };
    lire();
    return el("section.carte.ia-bloc", el("h3", "Pour tes programmes"), el("p.note", "Ton site ou ton API range et reprend des fichiers par n'importe lequel de ces serveurs, avec une clé. C'est la langue de S3 : presque tous les langages ont déjà de quoi la parler."),
      zone, el("div.cx-boutons", bouton("Lire seulement", "plus", () => neuve(false), ".petit"), bouton("Lire et écrire", "plus", () => neuve(true), ".petit.principal")));
  }

  page.append(el("p.note", "Je demande à chaque serveur…"));
  relire();
  return { page, lacher: (chemins) => (fichiers ? fichiers.lacher(chemins) : toast("Crée d'abord le stockage commun.")) };
}
