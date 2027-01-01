// « Crée ton mot de passe » (1er janvier 2027) : plein écran, à l'ouverture de
// la session, tant que le compte n'en a pas (grenos-exiger-mdp). Elle ne se
// ferme pas avant — sauf si la création échoue, où « Plus tard » apparaît :
// personne ne doit rester bloqué devant elle.
"use strict";
(function () {
  const { api, el, svg, habiller, aurore, pret } = window.grenos;

  (async function () {
    habiller(await api.appeler("apparence"));
    const e = await api.appeler("mdp_etat");
    document.body.append(aurore());

    const champ = (texte) => el("input.champ.grand-champ", { type: "password", placeholder: texte, "aria-label": texte, maxlength: 256, autocomplete: "new-password" });
    const mot = champ("Ton mot de passe");
    const confirme = champ("Le même, pour être sûr");
    const voir = el("input", { type: "checkbox" });
    voir.addEventListener("change", () => { mot.type = confirme.type = voir.checked ? "text" : "password"; });
    let auto = e.auto;
    const bascule = el("button.interrupteur", { role: "switch", type: "button", "aria-checked": String(auto), "aria-label": "Ouvrir ma session sans le demander",
      onclick: () => { auto = !auto; bascule.setAttribute("aria-checked", String(auto)); } });
    const erreur = el("div.erreur", { role: "alert" });
    const creer = el("button.bouton.principal.grand", { type: "button", onclick: () => envoyer() }, el("span", "Créer mon mot de passe"), svg("fleche"));
    const plusTard = el("button.bouton.discret", { type: "button", hidden: true, onclick: async () => {
      try { await api.appeler("mdp_plus_tard"); await api.appeler("mdp_fermer"); } catch (x) { erreur.textContent = String(x); }
    } }, "Plus tard");
    const carte = el("section.carte.verre.mp-carte",
      mot, confirme,
      el("label.mp-voir", voir, "Afficher le mot de passe"),
      el("div.ligne-option",
        el("div", el("b", "Ouvrir ma session sans le demander"), el("p.note", "Au démarrage seulement : il reste demandé au réveil du PC, et pour installer un logiciel.")),
        bascule),
      erreur,
      el("div.mp-actions", plusTard, creer));

    let enCours = false;
    async function envoyer() {
      if (enCours) return;
      erreur.textContent = "";
      if (!mot.value) { erreur.textContent = "Tape un mot de passe."; mot.focus(); return; }
      if (mot.value !== confirme.value) { erreur.textContent = "Les deux mots de passe ne sont pas identiques."; confirme.select(); confirme.focus(); return; }
      enCours = creer.disabled = true;
      creer.querySelector("span").textContent = "Un instant…";
      try {
        await api.appeler("mdp_creer", { mot: mot.value, confirme: confirme.value, auto });
        mot.value = confirme.value = "";
        fini();
      } catch (x) {
        erreur.textContent = String(x);
        plusTard.hidden = false;
      } finally {
        enCours = creer.disabled = false;
        creer.querySelector("span").textContent = "Créer mon mot de passe";
      }
    }

    function fini() {
      carte.replaceChildren(
        el("div.mp-fait", el("div.logo", svg("coche")),
          el("h2", "C'est fait"),
          el("p.sous", auto ? "Au démarrage, ta session s'ouvrira comme avant. Le mot de passe sera demandé au réveil du PC, et pour installer un logiciel ou changer un réglage important."
            : "Le mot de passe sera demandé à chaque démarrage, et pour administrer ce PC."),
          el("p.note", "Il se change dans Réglages › Compte.")));
      setTimeout(() => api.appeler("mdp_fermer"), 3200);
    }

    for (const c of [mot, confirme]) {
      c.addEventListener("input", () => { erreur.textContent = ""; });
      c.addEventListener("keydown", (k) => {
        if (k.key !== "Enter") return;
        k.preventDefault();
        if (c === mot && !confirme.value) confirme.focus(); else envoyer();
      });
    }

    document.body.append(el("main.page-mdp",
      el("header.mp-tete", el("div.logo", svg("cadenas")),
        el("h1.titre", "Crée ton mot de passe"),
        el("p.sous", `${e.nom ? e.nom + ", ce" : "Ce"} PC n'en a pas encore. Sans lui, n'importe quel programme peut tout y changer à ta place.`)),
      carte,
      el("p.note.mp-pied", "Choisis-en un que tu retiendras, et note-le en lieu sûr : personne ne peut le retrouver à ta place, pas même grenOS.")));
    // Déjà créé entre-temps (Réglages, un terminal) : rien à demander.
    if (e.protege) { carte.replaceChildren(el("p.sous", "Ce compte a déjà un mot de passe.")); plusTard.hidden = false; }
    pret();
    mot.focus();
  })();
})();
