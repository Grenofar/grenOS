// La première question : gérer des serveurs, ou en être un. La réponse est
// gardée, et chaque page a un bouton pour passer à l'autre. L'un n'empêche pas
// l'autre : un PC qui est un serveur le reste quand on en gère d'autres.
"use strict";

async function devenir(role) {
  sessionStorage.role = role;
  try { await api.appeler("choisir", { role }); } catch (e) { return toast(e, true); }
  location.reload();
}

function pageChoix() {
  const tuile = (icone, titre, texte, role) => el("button.tuile.ch-tuile", { onclick: () => devenir(role) }, el("span.pastille", svg(icone)), el("span", el("b", titre), el("small", texte)));
  document.body.append(el("main.ch", el("div.logo", svg("serveur")), el("h1.titre", "Que fait ce PC ?"), el("p.sous", "Tu pourras changer quand tu veux."), el("div.choix",
    tuile("grille", "Il gère des serveurs", "Tu les vois tous ici, et tu les commandes avec des boutons ou au clavier.", "gerer"),
    tuile("serveur", "C'est un serveur", "Un autre PC, avec GrenServeurs lui aussi, pourra le gérer. Tout ce qui est ici reste en place.", "hote"))));
}

(async () => {
  const d = await api.appeler("depart");
  habiller(d);
  document.body.prepend(el("div.aurore", el("div.tache.t1"), el("div.tache.t2")));
  const role = sessionStorage.role || d.role;
  (role === "gerer" ? pageGerer : role === "hote" ? pageHote : pageChoix)(d);
  const v = await api.appeler("nouvelle_version").catch(() => null);
  if (v) {
    const b = el("div.nouvelle", { role: "status" }, el("span", el("b", `GrenServeurs ${v} est sorti.`), ` Tu as la ${d.version}.`), bouton("Télécharger", "prendre", () => api.appeler("telecharger_version"), ".petit.principal"), outil("Plus tard", "croix", () => b.remove()));
    document.body.append(b);
  }
})();
