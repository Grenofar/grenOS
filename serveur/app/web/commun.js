// Ce que les deux fenêtres partagent : parler à Rust, dessiner, demander.
"use strict";

const TAURI = window.__TAURI__;
const api = {
  appeler: (commande, args) => TAURI.core.invoke(commande, args || {}),
  ecouter: (evenement, rappel) => TAURI.event.listen(evenement, (e) => rappel(e.payload)),
};

// L'en-tête déplace la fenêtre, double-clic l'agrandit : comme partout dans
// grenOS.
document.addEventListener("mousedown", (e) => {
  if (e.button !== 0 || !(e.target instanceof Element) || !e.target.closest("header") || e.target.closest("button, input, select, .choisir")) return;
  const f = TAURI.window.getCurrentWindow();
  (e.detail === 2 ? f.toggleMaximize() : f.startDragging()).catch(() => {});
});

// Des icônes en traits, dans la page : aucun thème à charger.
const TRACES = {
  serveur: '<rect x="3" y="4" width="18" height="7" rx="2"/><rect x="3" y="13" width="18" height="7" rx="2"/><path d="M7 7.5h.01M7 16.5h.01M11 7.5h6M11 16.5h6"/>',
  apercu: '<path d="M3 20.5h18M6.5 17v-5M12 17V4.5M17.5 17V9"/>',
  grille: '<rect x="3.5" y="3.5" width="7.5" height="7.5" rx="1.5"/><rect x="13" y="3.5" width="7.5" height="7.5" rx="1.5"/><rect x="3.5" y="13" width="7.5" height="7.5" rx="1.5"/><rect x="13" y="13" width="7.5" height="7.5" rx="1.5"/>',
  terminal: '<rect x="2.5" y="4" width="19" height="16" rx="2.5"/><path d="M7 9l3 3-3 3M13 15h4"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  retour: '<path d="M19 12H5M11 18l-6-6 6-6"/>',
  coche: '<path d="M5 12.5l4.5 4.5L19 7"/>',
  croix: '<path d="M6 6l12 12M18 6L6 18"/>',
  maj: '<path d="M21 12a9 9 0 11-3-6.7L21 8M21 3v5h-5"/>',
  paquet: '<path d="M21 8l-9-5-9 5 9 5 9-5zM3 8v8l9 5 9-5V8M12 13v8"/>',
  cpu: '<rect x="6" y="6" width="12" height="12" rx="2"/><path d="M9 2v4M15 2v4M9 18v4M15 18v4M2 9h4M2 15h4M18 9h4M18 15h4"/>',
  ram: '<rect x="2" y="7" width="20" height="10" rx="1.5"/><path d="M6 11v2M10 11v2M14 11v2M18 11v2"/>',
  disque: '<ellipse cx="12" cy="6" rx="8" ry="3"/><path d="M4 6v12c0 1.7 3.6 3 8 3s8-1.3 8-3V6M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3"/>',
  reseau: '<path d="M7 20V8M3.5 11.5L7 8l3.5 3.5M17 4v12M13.5 12.5L17 16l3.5-3.5"/>',
  eteindre: '<path d="M12 3v8"/><path d="M6.3 6.8a8 8 0 1011.4 0"/>',
  redemarrer: '<path d="M3 12a9 9 0 109-9 9.7 9.7 0 00-6.7 2.8L3 8M3 3v5h5"/>',
  dossier: '<path d="M3 7a2 2 0 012-2h4l2 2h8a2 2 0 012 2v8a2 2 0 01-2 2H5a2 2 0 01-2-2z"/>',
  fichier: '<path d="M14 3H7a2 2 0 00-2 2v14a2 2 0 002 2h10a2 2 0 002-2V8z"/><path d="M14 3v5h5"/>',
  envoyer: '<path d="M12 16V4M7 9l5-5 5 5M4 16v3a2 2 0 002 2h12a2 2 0 002-2v-3"/>',
  prendre: '<path d="M12 4v12M7 11l5 5 5-5M4 19h16"/>',
  crayon: '<path d="M4 20h4L19 9l-4-4L4 16zM13 7l4 4"/>',
  poubelle: '<path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/>',
  lire: '<path d="M7 4l13 8-13 8z"/>',
  arreter: '<rect x="6" y="6" width="12" height="12" rx="2"/>',
  texte: '<path d="M4 6h16M4 12h16M4 18h10"/>',
  loupe: '<circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/>',
  ordinateur: '<rect x="4" y="5" width="16" height="11" rx="1.5"/><path d="M2 19.5h20"/>',
  bouclier: '<path d="M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6z"/><path d="M9 12l2 2 4-4"/>',
  reunir: '<circle cx="12" cy="5" r="2.5"/><circle cx="5" cy="18" r="2.5"/><circle cx="19" cy="18" r="2.5"/><path d="M10.8 7.2L6.2 15.8M13.2 7.2l4.6 8.6M7.5 18h9"/>',
  cle: '<circle cx="8" cy="15" r="4"/><path d="M11 12l8-8M16 7l3 3"/>',
  ia: '<path d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9zM18.5 15l.9 2.1 2.1.9-2.1.9-.9 2.1-.9-2.1-2.1-.9 2.1-.9z"/>',
  copier: '<rect x="9" y="9" width="11" height="11" rx="2.5"/><path d="M5 15H4.5A1.5 1.5 0 013 13.5v-9A1.5 1.5 0 014.5 3h9A1.5 1.5 0 0115 4.5V5"/>',
  page: '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3a14 14 0 010 18M12 3a14 14 0 000 18"/>',
};

// el("div.carte", {onclick}, enfant, "texte", …). Le texte est toujours posé
// comme du TEXTE : ce qui vient d'un serveur ne devient jamais du HTML.
function el(selecteur, attributs, ...enfants) {
  const [balise, ...classes] = selecteur.split(".");
  const n = document.createElement(balise || "div");
  if (classes.length) n.className = classes.join(" ");
  if (attributs != null && (typeof attributs !== "object" || attributs instanceof Node || Array.isArray(attributs))) {
    enfants.unshift(attributs);
    attributs = null;
  }
  for (const [cle, valeur] of Object.entries(attributs || {})) {
    if (cle.startsWith("on")) n.addEventListener(cle.slice(2), valeur);
    else if (valeur !== false && valeur != null) n.setAttribute(cle, valeur === true ? "" : valeur);
  }
  for (const e of enfants.flat(2)) {
    if (e == null || e === false) continue;
    n.append(e instanceof Node ? e : document.createTextNode(String(e)));
  }
  return n;
}

function svg(nom) {
  const s = el("span.svg");
  s.innerHTML = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${TRACES[nom] || ""}</svg>`;
  return s;
}

function habiller({ theme, accent, effets }) {
  const h = new Date().getHours();
  const r = document.documentElement;
  r.dataset.theme = theme === "jour" || theme === "nuit" ? theme : h >= 7 && h < 19 ? "jour" : "nuit";
  r.dataset.accent = accent;
  r.dataset.effets = effets;
}

function bouton(texte, icone, action, genre = "") {
  return el(`button.bouton${genre}`, { onclick: action }, icone && svg(icone), texte);
}

function outil(titre, icone, action, genre = "") {
  return el(`button.bouton-icone${genre}`, { title: titre, "aria-label": titre, onclick: action }, svg(icone));
}

// Un bouton occupé ne se clique pas deux fois, et l'erreur se lit en bas.
async function occupe(b, faire) {
  b.disabled = true;
  try { return await faire(); } catch (e) { toast(e, true); } finally { b.disabled = false; }
}

function toast(texte, mal = false) {
  document.querySelector(".toast")?.remove();
  const t = el(`div.toast${mal ? ".mal" : ""}`, { role: "status" }, String(texte));
  document.body.append(t);
  setTimeout(() => t.remove(), mal ? 8000 : 4000);
}

// Une question au-dessus de la page. Échap ou le fond la ferme.
function dialogue(titre, ...contenu) {
  const avant = document.activeElement;
  const d = el("div.cx-dialogue.carte", { role: "dialog", "aria-modal": "true", "aria-label": titre }, el("h2", titre), ...contenu);
  const fond = el("div.cx-fond", d);
  const fermer = () => { fond.remove(); document.removeEventListener("keydown", touche); avant?.focus?.(); fermer.apres?.(); };
  const touche = (e) => { if (e.key === "Escape" && fond === [...document.querySelectorAll(".cx-fond")].pop() && !fermer.bloque) fermer(); };
  fond.addEventListener("mousedown", (e) => { if (e.target === fond && !fermer.bloque) fermer(); });
  document.addEventListener("keydown", touche);
  document.body.append(fond);
  (d.querySelector("input") || d.querySelector("button"))?.focus();
  return { fermer, boite: d };
}

// « Vraiment ? » Le bouton dit ce qu'il va faire. Rend vrai ou faux.
function confirmer(titre, texte, geste, danger = true) {
  return new Promise((ok) => {
    let oui = false;
    const d = dialogue(titre, el("p.sous", texte), el("div.cx-boutons",
      bouton("Annuler", null, () => d.fermer(), ".discret"),
      bouton(geste, null, () => { oui = true; d.fermer(); }, danger ? ".danger" : ".principal")));
    d.fermer.apres = () => ok(oui);
  });
}

// Une ligne à écrire. Rend le texte, ou null.
function saisir(titre, valeur, geste, aide = "") {
  return new Promise((ok) => {
    let rep = null;
    const c = el("input.champ", { value: valeur, "aria-label": titre, spellcheck: "false", autocomplete: "off" });
    const valider = () => { rep = c.value.trim() || null; d.fermer(); };
    c.addEventListener("keydown", (e) => { if (e.key === "Enter") valider(); });
    const d = dialogue(titre, aide && el("p.note", aide), c, el("div.cx-boutons", bouton("Annuler", null, () => d.fermer(), ".discret"), bouton(geste, null, valider, ".principal")));
    d.fermer.apres = () => ok(rep);
    c.select();
  });
}

// Le presse-papiers du navigateur, ou l'ancienne façon s'il refuse.
async function copier(texte) {
  try { await navigator.clipboard.writeText(texte); } catch {
    const z = el("textarea", { style: "position:fixed;opacity:0" });
    z.value = texte;
    document.body.append(z);
    z.select();
    const bien = document.execCommand("copy");
    z.remove();
    if (!bien) return toast("La copie n'a pas marché : sélectionne le texte à la main.", true);
  }
  toast("Copié.");
}

function taille(o) {
  if (o < 1000) return `${Math.round(o)} o`;
  const u = ["Ko", "Mo", "Go", "To"];
  let i = -1;
  do { o /= 1000; i++; } while (o >= 999.5 && i < 3);
  return `${o < 10 ? o.toFixed(1).replace(".", ",") : Math.round(o)} ${u[i]}`;
}

function duree(s) {
  const j = Math.floor(s / 86400), h = Math.floor(s / 3600) % 24, m = Math.floor(s / 60) % 60;
  return j ? `${j} j ${h} h` : h ? `${h} h ${m} min` : `${Math.max(1, m)} min`;
}

const pourcent = (x) => `${Math.round(x * 100)} %`;

// ---- Ce qui parle en route (commandes, installations, transferts) ----------
const FLUX = new Map();
let dernierFlux = Date.now();
api.ecouter("flux", (m) => FLUX.get(m.cle)?.(m));

function flux(rappel) {
  const cle = ++dernierFlux;
  FLUX.set(cle, rappel);
  return cle;
}

// Lance une opération sur un serveur. `dire` reçoit chaque morceau ; la
// promesse rend {fin, dossier, erreur}.
function suivre(id, op, args, dire) {
  return new Promise((ok) => {
    const cle = flux((m) => {
      dire(m);
      if (m.fin != null) { FLUX.delete(cle); ok(m); }
    });
    api.appeler("suivre", { id, op, args, cle }).catch((e) => { FLUX.delete(cle); ok({ fin: 1, erreur: String(e) }); });
  });
}

// Les couleurs et les déplacements de curseur d'un terminal n'ont pas de sens
// ici ; une ligne qui se réécrit (« 45 % ») ne garde que sa fin.
function propre(t) {
  // eslint-disable-next-line no-control-regex
  return t.replace(/\x1b\[[0-9;?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(\x07|\x1b\\)|\x1b[@-Z\\-_]/g, "").replace(/\r\n/g, "\n").replace(/[^\n]*\r(?=[^\n])/g, "").replace(/[\x00-\x08\x0b-\x1f\x7f]/g, "");
}

// La fenêtre d'une installation : une phrase, et le détail pour qui le veut.
// Rend vrai si tout s'est bien passé.
function travail(titre, id, op, args) {
  return new Promise((ok) => {
    let bien = false;
    const phrase = el("div.phrase", "Un instant…");
    const barre = el("div.progression.cherche", el("i"));
    const journal = el("pre.journal");
    const details = el("details", el("summary", "Voir le détail"), journal);
    const fin = bouton("Fermer", null, () => d.fermer());
    fin.disabled = true;
    const d = dialogue(titre, phrase, barre, details, el("div.cx-boutons", fin));
    d.boite.classList.add("installation");
    d.fermer.bloque = true;
    d.fermer.apres = () => ok(bien);
    suivre(id, op, args, (m) => {
      if (!m.sortie) return;
      const t = propre(m.sortie);
      journal.append(t);
      journal.scrollTop = journal.scrollHeight;
      const l = t.split("\n").reverse().find((x) => /^(Get:|Unpacking|Setting up|Removing|Réception|Dépaquetage|Paramétrage|Suppression)/.test(x));
      if (l) phrase.textContent = /^(Get:|Réc)/.test(l) ? "Téléchargement…" : /^(Rem|Sup)/.test(l) ? "Suppression…" : "Installation…";
    }).then((r) => {
      bien = r.fin === 0;
      barre.classList.remove("cherche");
      barre.firstChild.style.width = "100%";
      phrase.textContent = bien ? "C'est fait." : r.erreur || "Ça n'a pas marché. Le détail dit pourquoi.";
      details.open = !bien;
      d.fermer.bloque = false;
      fin.disabled = false;
      fin.focus();
    });
  });
}
