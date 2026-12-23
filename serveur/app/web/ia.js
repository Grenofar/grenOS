// La page « IA » : brancher Claude ou une autre sur ses serveurs, décider ce
// qu'elle peut faire, et lire ce qu'elle a fait.
"use strict";

const NIVEAUX = [
  ["tout", "Tout faire", "Elle voit et commande tes serveurs, comme toi."],
  ["lecture", "Regarder seulement", "Elle voit leur état et leurs fichiers, sans rien changer."],
  ["rien", "Couper", "Elle ne voit plus rien. Le JSON peut rester en place."],
];
const GESTES = { serveurs: "a regardé tous les serveurs", etat: "a regardé l'état", commande: "a lancé", services: "a regardé les services", service: "a agi sur le service", journal: "a lu le journal", applications: "a regardé les applications", application: "s'est occupée d'une application", fichiers: "a regardé les fichiers", envoyer: "a envoyé un fichier", prendre: "a pris un fichier", ranger: "a rangé", alimentation: "alimentation", relier: "a relié un serveur", fiche: "a changé la fiche" };

function pageIA() {
  const page = el("div.sv-colonne");
  let e = null;
  const relire = async () => { try { e = await api.appeler("ia_etat"); dessiner(); } catch (x) { toast(x, true); } };

  function dessiner() {
    const quand = (s) => new Date(s * 1000).toLocaleString("fr-FR", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
    page.replaceChildren(
      el("section.carte.ia-bloc", el("h3", "Ce qu'elle peut faire"), el("div.choix", { role: "radiogroup", "aria-label": "Ce que l'IA peut faire" }, NIVEAUX.map(([cle, nom, texte]) =>
        el("button.tuile", { role: "radio", "aria-checked": String(e.permis === cle), onclick: async () => { try { await api.appeler("ia_permettre", { quoi: cle }); } catch (x) { toast(x, true); } relire(); } },
          el("span", el("b", nom), el("small", texte)), el("span.coche", svg("coche")))))),
      ...(e.ia.length ? [el("section.carte.ia-bloc", el("h3", "Les IA de ce PC"), el("div.lignes", e.ia.map((x) => {
        const b = bouton(x.branchee ? "Débrancher" : "Brancher", null, () => occupe(b, async () => {
          await api.appeler("ia_brancher", { nom: x.nom, oui: !x.branchee });
          toast(x.branchee ? `${x.nom} n'a plus accès à tes serveurs.` : `C'est branché. Ferme ${x.nom} et rouvre-le.`);
          await relire();
        }), x.branchee ? ".petit" : ".petit.principal");
        return el("div.ligne", el("span.icone", svg("ia")), el("div.sv-nom", el("span.nom", x.nom), el("div.detail", x.branchee ? "Branchée à tes serveurs" : "Pas encore branchée")), el("span.valeur.sv-gestes", b));
      })))] : []),
      el("section.carte.ia-bloc", el("div.ia-tete", el("h3", "Pour une autre IA"), bouton("Copier le JSON", "copier", () => copier(e.json), ".petit.principal")),
        el("p.note", "Colle ce JSON dans les réglages MCP de ton IA, puis relance-la. Il n'y a ni clé ni mot de passe : elle passe par GrenServeurs, sur ce PC."),
        el("pre.ia-json", e.json)),
      el("section.carte.ia-bloc", el("div.ia-tete", el("h3", "Ce qu'elle a fait"), outil("Relire", "maj", relire)), e.journal.length
        ? el("div.lignes", e.journal.slice(0, 40).map((x) => el("div.ligne", el(`span.point${x.bien ? ".vert" : ".rouge"}`, { title: x.bien ? "Réussi" : "Raté" }),
          el("div.sv-nom", el("span", `${x.serveur ? `${x.serveur} : ` : ""}${GESTES[x.outil] || x.outil}`), x.quoi && el("code.ia-quoi", x.quoi)), el("span.valeur", quand(x.quand)))))
        : el("p.note", "Rien pour l'instant.")),
    );
  }
  page.append(el("p.note", "Un instant…"));
  relire();
  return page;
}
