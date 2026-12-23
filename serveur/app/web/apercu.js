// L'aperçu : les requêtes faites aux serveurs, la place prise et restante, le
// temps allumé. Tout est compté sur ce PC (outils/src/activite.rs).
"use strict";

const REQUETES = {
  etat: "État", commande: "Commande", services: "Liste des services", service: "Service", journal: "Journal", applis: "Liste des applications", chercher: "Recherche d'une application", appli: "Application",
  stockage: "Liste des fichiers", creer: "Nouveau dossier", effacer: "Suppression", renommer: "Changement de nom", envoyer: "Envoi d'un fichier", prendre: "Téléchargement", alimentation: "Alimentation", commun: "Stockage commun", commun_installer: "Installation du stockage commun",
};

function pageApercu(serveurs, ouvrir) {
  const tuiles = el("div.ap-tuiles"), pcs = el("div.ap-pcs"), filtres = el("div.gs-puces"), liste = el("div.lignes"), note = el("p.note");
  let a = null, qui = "tous", combien = 20, montre = "";
  const nombre = (n) => n.toLocaleString("fr-FR");
  const jour = (s) => new Date(s * 1000).toLocaleDateString("fr-FR", { day: "numeric", month: "long" });
  const quand = (s) => new Date(s * 1000).toLocaleString("fr-FR", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
  const de = (s) => a.serveurs[s.id];
  const enLigne = (s) => s.etat && !s.erreur;

  function dessiner() {
    // Un conteneur a le disque et l'horloge du PC qui le fait tourner : on ne
    // les compte qu'une fois.
    const double = (s) => de(s).conteneur && serveurs().some((o) => o !== s && o.adresse === s.adresse && de(o) && !de(o).conteneur);
    const vus = serveurs().filter((s) => de(s) && !double(s));
    const [pris, total] = vus.reduce(([u, t], s) => [u + de(s).disque[0], t + de(s).disque[1]], [0, 0]);
    const tuile = (icone, nom, valeur, detail) => el("section.carte.ap-tuile", el("div.jauge-tete", svg(icone), nom), el("b", valeur), el("span.note", detail));
    tuiles.replaceChildren(
      tuile("apercu", "Requêtes", nombre(a.requetes), `dont ${nombre(a.aujourdhui)} aujourd'hui`),
      tuile("disque", "Espace utilisé", total ? taille(pris) : "…", total ? `sur ${taille(total)}` : "Pas encore vu"),
      tuile("dossier", "Espace restant", total ? taille(total - pris) : "…", total ? `${pourcent(1 - pris / total)} de libre` : "Pas encore vu"),
      tuile("eteindre", "Temps allumé", vus.length ? duree(vus.reduce((n, s) => n + de(s).allume, 0)) : "…", `${serveurs().filter(enLigne).length} sur ${serveurs().length} en ligne`));

    const focus = [...pcs.children].indexOf(document.activeElement);
    pcs.replaceChildren(...serveurs().map((s) => {
      const m = de(s);
      const [u, t] = m?.disque || [0, 0];
      const part = t ? u / t : 0;
      return el("button.ap-pc", { onclick: () => ouvrir(s) },
        el("span.ap-nom", el(`span.point${s.erreur ? ".rouge" : s.etat ? ".vert" : ""}`), el("span.sv-nom", el("b", s.nom), el("span.note", enLigne(s) ? `Allumé depuis ${duree(s.etat.allume)}` : s.erreur ? `Ne répond pas${m?.vu ? `, vu le ${quand(m.vu)}` : ""}` : "Connexion…"))),
        el("span.jauge", el("span.jauge-tete", t ? `${taille(u)} utilisés` : "Pas encore vu", t > 0 && el("b", `${taille(t - u)} restants`)), el(`span.progression${part >= .92 ? ".rouge" : part >= .8 ? ".orange" : ""}`, el("i", { style: `width:${(part * 100).toFixed(1)}%` }))),
        el("span.ap-fait", el("b", nombre(m?.requetes || 0)), el("span.note", m?.requetes > 1 ? "requêtes" : "requête")),
        el("span.ap-fait", { title: m?.premier ? `Compté depuis le ${jour(m.premier)}` : false }, el("b", m?.allume ? duree(m.allume) : "…"), el("span.note", "allumé en tout")));
    }));
    pcs.children[focus]?.focus();
    lister();
  }

  // Elle ne se redessine que si elle change : on peut y lire et y copier.
  function lister() {
    const v = a.recentes.filter((x) => qui === "tous" || (x.qui === "ia") === (qui === "ia"));
    const cle = [qui, combien, v.length, v[0]?.quand, a.requetes].join();
    note.textContent = `Compté depuis le ${jour(a.depuis)} : ${nombre(a.ia)} par l'IA, ${nombre(a.ratees)} ratée${a.ratees > 1 ? "s" : ""}. En plus, GrenServeurs a vérifié tout seul l'état de tes serveurs ${nombre(a.auto)} fois.`;
    if (cle === montre) return;
    montre = cle;
    filtres.replaceChildren(...[["tous", "Toutes"], ["toi", "Toi"], ["ia", "IA"]].map(([k, nom]) => el("button.puce-filtre", { "aria-pressed": String(qui === k), onclick: () => { qui = k; combien = 20; lister(); } }, nom)),
      el("span.pousse"), ...(a.recentes.length ? [outil("Effacer cette liste", "poubelle", async () => {
        if (!await confirmer("Effacer cette liste ?", "Le détail des requêtes s'en va. Les nombres restent.", "Effacer")) return;
        try { await api.appeler("activite_effacer"); } catch (e) { toast(e, true); }
        relire();
      })] : []));
    liste.replaceChildren(...(v.length ? v.slice(0, combien).map((x) => el("div.ligne", el(`span.point${x.bien ? ".vert" : ".rouge"}`, { title: x.bien ? "Réussie" : "Ratée" }),
      el("div.sv-nom", el("span", `${serveurs().find((s) => s.id === x.id)?.nom || x.nom} : ${REQUETES[x.op] || x.op}`), x.quoi && el("code.ia-quoi", x.quoi)),
      el("span.valeur", `${x.qui === "ia" ? "IA" : "Toi"}, ${quand(x.quand)}`))) : [el("p.note", "Rien pour l'instant.")]),
      ...(v.length > combien ? [bouton("En voir plus", null, () => { combien += 40; lister(); }, ".petit.ap-plus")] : a.requetes > v.length && v.length && qui === "tous" ? [el("p.note.ap-plus", `Le détail s'arrête aux ${v.length} dernières.`)] : []));
  }

  async function relire() {
    try { a = await api.appeler("activite"); dessiner(); } catch (e) { if (!a) toast(e, true); }
  }
  relire();
  return { page: el("div.sv-colonne", tuiles, el("section.carte", el("h3", "Chaque PC"), pcs), el("section.carte.ia-bloc", el("h3", "Les requêtes"), note, filtres, liste)), maj: relire };
}
