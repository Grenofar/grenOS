// GrenLink : le compagnon iPhone (16 décembre).
//
// Appairer un téléphone par un code, voir les téléphones appairés, et les
// interrupteurs — tous ÉTEINTS au départ, GrenLink lui-même compris (1er
// janvier 2027 : aucun port ouvert avant) : le réveil à distance (le PC reste
// réveillable par le téléphone pendant la veille), Claude Code depuis le
// téléphone, et recevoir des fichiers d'appareils non appairés.
//
// La page relit l'état toutes les trois secondes : un téléphone qui vient de
// taper le code apparaît tout seul, et le compte à rebours du code avance.
"use strict";
(function () {
  const { api, el, svg, habiller, aurore, pret, toast } = window.grenos;
  const D = {};
  let etat = null;
  let occupe = false;

  const MODES = [
    ["plan", "Lecture seule", "Claude lit et propose, sans rien modifier ni lancer."],
    ["acceptEdits", "Modifier les fichiers", "Claude modifie les fichiers du dossier ; les autres commandes sont refusées."],
    ["bypassPermissions", "Tout permettre", "Claude lance aussi des commandes sans demander. À réserver à un téléphone que toi seul utilises."],
  ];

  function interrupteur(rappel) {
    const b = el("button.interrupteur", { role: "switch", "aria-checked": "false" });
    b.addEventListener("click", async () => {
      if (b.disabled) return;
      const v = b.getAttribute("aria-checked") !== "true";
      b.disabled = true;
      try { await rappel(v); } finally { b.disabled = false; }
    });
    return b;
  }

  function poser(inter, v) { inter.setAttribute("aria-checked", v ? "true" : "false"); }

  async function regler(cle, valeur) {
    occupe = true;
    try {
      await api.appeler("grenlink_regler", { cle, valeur: String(valeur) });
    } catch (e) {
      toast(String(e));
    } finally {
      occupe = false;
      await rafraichir();
    }
  }

  function section(icone, titre, sous, droite, ...contenu) {
    return el("section.gl-carte.carte.verre",
      el("div.gl-haut", el("span.gl-icone", svg(icone)), el("div.gl-titre", el("strong", titre), sous ? el("small", sous) : null), droite),
      ...contenu);
  }

  function date(secondes) {
    if (!secondes) return "";
    return new Date(secondes * 1000).toLocaleDateString("fr-FR", { day: "numeric", month: "long" });
  }

  function poserTelephones(liste) {
    D.telephones.replaceChildren(...(liste.length ? liste.map((t) =>
      el("div.gl-ligne",
        el("span.gl-icone.petite", svg("telephone")),
        el("div.gl-titre", el("strong", t.nom), el("small", `appairé le ${date(t.depuis)}`)),
        el("button.bouton.petit.danger", { onclick: () => regler("oublier", t.empreinte) }, "Retirer")))
      : [el("p.note", "Aucun téléphone pour l'instant. Tape le code ci-dessus dans l'app GrenLink.")]));
  }

  function poserClaude(e) {
    poser(D.interClaude, e.claude);
    D.detailClaude.classList.toggle("cache", !e.claude);
    for (const r of D.modes.querySelectorAll("input")) r.checked = r.value === e.claudeMode;
    if (!e.claudeInstalle) {
      D.etatClaude.replaceChildren(el("span.gl-pastille.attention", "Claude Code n'est pas installé sur ce PC"));
      D.connecter.classList.add("cache");
    } else if (e.claudeConnecte) {
      D.etatClaude.replaceChildren(el("span.gl-pastille.bien", "Claude Code est connecté"));
      D.connecter.classList.add("cache");
    } else {
      D.etatClaude.replaceChildren(el("span.gl-pastille.attention", "Claude Code n'est pas encore connecté sur ce PC"));
      D.connecter.classList.toggle("cache", !e.claude);
    }
  }

  function poserReveil(e) {
    poser(D.interReveil, e.reveil);
    const carte = e.interface ? `${e.wifi ? "la carte Wi-Fi" : "la carte Ethernet"} (${e.interface})` : "aucune carte réseau";
    D.noteReveil.textContent = !e.reveil ? ""
      : e.reveilPose ? `Prêt : ${carte} écoute le signal de réveil pendant la veille.${e.wifi ? " En Wi-Fi, ça ne marche que si la carte le permet : en cas de doute, branche un câble." : ""}`
      : `NetworkManager n'a pas gardé le réglage sur ${carte}.`;
  }

  async function rafraichir() {
    let e;
    try { e = await api.appeler("grenlink_etat"); } catch (err) { D.sous.textContent = String(err); return; }
    if (!e) return;
    etat = e;
    poser(D.interActif, e.actif);
    D.corps.classList.toggle("cache", !e.actif);
    D.sous.textContent = !e.actif ? "Éteint : ce PC n'écoute pas le réseau." : e.localsend ? "L'app LocalSend est ouverte : GrenLink reprend dès qu'elle se ferme." : e.service ? `Ce PC : ${e.nom}${e.adresse ? " · " + e.adresse : ""}` : "GrenLink démarre… Si ce message reste, ferme puis rouvre ta session.";
    if (e.code) {
      D.code.textContent = `${e.code.code.slice(0, 3)} ${e.code.code.slice(3)}`;
      D.code.classList.remove("vide");
      D.reste.textContent = `Valable encore ${Math.floor(e.code.reste / 60)} min ${String(e.code.reste % 60).padStart(2, "0")} s`;
    } else {
      D.code.textContent = "––– –––";
      D.code.classList.add("vide");
      D.reste.textContent = "Touche « Nouveau code » pour appairer un téléphone.";
    }
    poserTelephones(e.telephones || []);
    if (occupe) return;
    poserReveil(e);
    poserClaude(e);
    poser(D.interTous, e.tous);
  }

  (async function () {
    habiller(await api.appeler("apparence"));
    document.body.append(aurore());
    D.sous = el("small.note", "Lecture de l'état…");
    D.interActif = interrupteur((v) => regler("actif", v ? "oui" : "non"));
    D.corps = el("div.gl-corps.cache");
    D.code = el("div.gl-code.vide", "––– –––");
    D.reste = el("small.note");
    D.telephones = el("div.gl-liste");
    D.interReveil = interrupteur((v) => regler("reveil", v ? "oui" : "non"));
    D.noteReveil = el("p.note.gl-note");
    D.interClaude = interrupteur((v) => regler("claude", v ? "oui" : "non"));
    D.etatClaude = el("div");
    D.connecter = el("button.bouton.petit.cache", { onclick: () => api.appeler("grenlink_connecter_claude").catch((e) => toast(String(e))) }, "Connecter Claude Code…");
    D.modes = el("div.gl-modes", MODES.map(([valeur, titre, texte]) =>
      el("label.gl-mode",
        el("input", { type: "radio", name: "mode", value: valeur, onchange: () => regler("claude_mode", valeur) }),
        el("span", el("strong", titre), el("small", texte)))));
    D.detailClaude = el("div.gl-detail.cache",
      el("div.gl-ligne-etat", D.etatClaude, D.connecter),
      el("p.gl-etiquette", "Ce que Claude peut faire depuis le téléphone"),
      D.modes);
    D.interTous = interrupteur((v) => regler("tous", v ? "oui" : "non"));

    document.body.append(el("div.page-grenlink",
      el("header.tete", el("div.logo", svg("telephone")), el("div", el("h1", "GrenLink"), D.sous)),
      el("p.gl-intro", "Ton iPhone et ce PC sur le même Wi-Fi : envoyer des fichiers et des messages, mettre le PC en veille, le réveiller, voir son écran, et parler à Claude Code."),

      section("wifi", "GrenLink", "Allumé, tes téléphones trouvent ce PC sur ton réseau. Éteint, aucun port n'est ouvert.", D.interActif),
      D.corps));
    D.corps.append(
      section("cadenas", "Appairer un téléphone", "Dans l'app GrenLink de l'iPhone : onglet PC › Appairer, puis tape ce code.",
        el("button.bouton.petit", { onclick: async () => { await api.appeler("grenlink_code").catch((e) => toast(String(e))); rafraichir(); } }, "Nouveau code"),
        el("div.gl-bloc-code", D.code, D.reste)),

      section("telephone", "Téléphones appairés", "Ils pilotent ce PC. Quand l'un d'eux envoie un fichier, ce PC te demande d'abord : clique sur la notification pour le recevoir.", null, D.telephones),

      section("eclair", "Réveil à distance", "Le PC reste visible pour tes téléphones pendant la veille, et ils peuvent le réveiller.",
        D.interReveil, D.noteReveil),

      section("code", "Claude Code sur le téléphone", "Reprendre tes discussions avec Claude et lui donner du travail sur ce PC, depuis l'iPhone.",
        D.interClaude, D.detailClaude),

      section("wifi", "Recevoir de tous les appareils du Wi-Fi", "Accepter sans demander les fichiers de n'importe quel appareil (LocalSend…). À la maison seulement, jamais sur un Wi-Fi public.",
        D.interTous,
        el("div.gl-ligne-etat", el("button.bouton.petit.discret", { onclick: () => api.appeler("grenlink_dossier").catch((e) => toast(String(e))) }, "Ouvrir le dossier des fichiers reçus"))));
    pret();
    await rafraichir();
    setInterval(() => { if (!document.hidden) rafraichir(); }, 3000);
  })();
})();
