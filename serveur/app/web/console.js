// La partie 100 % commande : pour un serveur, ou pour plusieurs à la fois.
//
// Le dossier est gardé d'une commande à l'autre, l'historique aussi (flèches
// haut et bas). Une commande qui pose une question reçoit la ligne qu'on écrit
// pendant qu'elle tourne ; quand elle attend un mot de passe (sudo, passwd), le
// serveur le dit, et ce qu'on tape ne s'affiche plus.
"use strict";

const HISTORIQUE = [];
const SORTIE_MAX = 400000;

// `cibles()` rend les serveurs visés au moment où l'on valide.
function creerConsole(cibles) {
  const dossiers = {};
  let enRoute = [];
  let rang = null;
  const ecran = el("div.cs-ecran", { tabindex: "0", "aria-label": "Résultat des commandes" });
  const invite = el("span.cs-invite", "$");
  const ligne = el("input.cs-ligne", { spellcheck: "false", autocomplete: "off", autocapitalize: "off", "aria-label": "Commande", placeholder: "Écris une commande, puis Entrée" });
  const stop = bouton("Arrêter", "arreter", () => enRoute.forEach((c) => c.numero && api.appeler("signaler", { id: c.id, op: "arreter", cible: c.numero })), ".petit.danger");
  stop.hidden = true;

  const colle = () => ecran.scrollHeight - ecran.scrollTop - ecran.clientHeight < 40;
  const ecrire = (ou, texte, genre = "") => {
    const bas = colle();
    // Des nœuds de texte : la page reste légère même avec des milliers de lignes.
    ou.append(genre ? el(`span${genre}`, texte) : texte);
    while (ou.textContent.length > SORTIE_MAX && ou.firstChild !== ou.lastChild) ou.firstChild.remove();
    if (bas) ecran.scrollTop = ecran.scrollHeight;
  };
  // Ceux qui attendent un mot de passe : eux seuls le recevront.
  const secrets = () => enRoute.filter((c) => c.secret);
  // Une ligne du terminal fait la largeur de l'écran : « systemctl status » ne
  // coupe pas ses phrases pour rien.
  const colonnes = () => {
    const m = el("pre.cs-sortie", { style: "position:absolute;visibility:hidden;width:auto" }, "0".repeat(100));
    ecran.append(m);
    const n = Math.floor((ecran.clientWidth - 48) / (m.getBoundingClientRect().width / 100));
    m.remove();
    return Number.isFinite(n) ? n : 100;
  };
  const inviteDe = () => {
    const c = cibles();
    const n = secrets().length;
    // Un mot de passe à moitié tapé ne doit pas apparaître quand la question passe.
    if (!n && ligne.type === "password") ligne.value = "";
    ligne.type = n ? "password" : "text";
    ligne.setAttribute("aria-label", n ? "Mot de passe" : "Commande");
    if (n) {
      invite.textContent = n > 1 ? `Mot de passe (${n} serveurs)` : "Mot de passe";
      ligne.placeholder = "Il ne s'affiche pas, et n'est gardé nulle part";
      stop.hidden = false;
      return;
    }
    invite.textContent = enRoute.length ? "›" : c.length === 1 ? `${dossiers[c[0].id] || "~"} ${c[0].windows ? ">" : "$"}` : `${c.length} serveurs $`;
    stop.hidden = !enRoute.length;
    ligne.placeholder = enRoute.length ? "La commande tourne : ce que tu écris lui est envoyé" : "Écris une commande, puis Entrée";
  };

  function valider() {
    const texte = ligne.value;
    ligne.value = "";
    if (enRoute.length) {
      (secrets().length ? secrets() : enRoute).forEach((c) => {
        if (!c.numero) return;
        api.appeler("signaler", { id: c.id, op: "entree", cible: c.numero, texte: `${texte}\n` });
        // Un vrai terminal répète lui-même ce qu'on tape, sauf un mot de passe.
        if (!c.terminal) ecrire(c.sortie, `${texte}\n`, ".cs-moi");
      });
      return;
    }
    if (!texte.trim()) return;
    if (HISTORIQUE.at(-1) !== texte) HISTORIQUE.push(texte);
    rang = null;
    if (texte.trim() === "clear" || texte.trim() === "cls") { ecran.replaceChildren(); return; }
    const c = cibles();
    if (!c.length) { toast("Choisis au moins un serveur.", true); return; }
    ecran.append(el("div.cs-commande", el("span.cs-invite", invite.textContent), texte));
    const large = colonnes();
    enRoute = c.map((s) => {
      const sortie = el("pre.cs-sortie");
      const etat = el("span.badge", "en cours");
      if (c.length > 1) ecran.append(el("div.cs-qui", s.nom, etat));
      ecran.append(sortie);
      const x = { id: s.id, sortie, numero: null, terminal: false, secret: false };
      // Un « \r » en attente de la suite, ou une ligne pas finie, s'écrit
      // telle quelle : attendre cacherait une question (« Continuer ? »).
      suivre(s.id, "commande", { texte, dossier: dossiers[s.id] || "", terminal: !s.windows, colonnes: large }, (m) => {
        if (m.numero) x.numero = m.numero;
        if (m.terminal) x.terminal = true;
        if (m.secret != null) { x.secret = m.secret; inviteDe(); }
        if (m.sortie) ecrire(sortie, propre(m.sortie));
      }).then((r) => {
        if (r.dossier) dossiers[s.id] = r.dossier;
        if (r.erreur) ecrire(sortie, `${r.erreur}\n`, ".cs-mal");
        else if (r.fin && c.length === 1) ecrire(sortie, `[code ${r.fin}]\n`, ".cs-mal");
        if (sortie.textContent && !sortie.textContent.endsWith("\n")) ecrire(sortie, "\n");
        etat.textContent = r.erreur ? "injoignable" : r.fin ? `code ${r.fin}` : "fait";
        etat.classList.add(r.erreur || r.fin ? "danger" : "ok");
        enRoute = enRoute.filter((y) => y !== x);
        inviteDe();
      });
      return x;
    });
    ecran.scrollTop = ecran.scrollHeight;
    inviteDe();
  }

  ligne.addEventListener("keydown", (e) => {
    if (e.key === "Enter") valider();
    else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      if (ligne.type === "password") return;
      rang = Math.max(0, Math.min(HISTORIQUE.length, (rang ?? HISTORIQUE.length) + (e.key === "ArrowUp" ? -1 : 1)));
      ligne.value = HISTORIQUE[rang] || "";
    } else if (e.ctrlKey && e.key === "c" && enRoute.length && ligne.selectionStart === ligne.selectionEnd) stop.click();
    else if (e.ctrlKey && e.key === "l") { e.preventDefault(); ecran.replaceChildren(); }
  });
  // Un clic dans le vide ramène au clavier ; une sélection reste une sélection.
  ecran.addEventListener("click", () => { if (!String(getSelection())) ligne.focus(); });

  const page = el("div.cs", ecran, el("div.cs-bas", invite, ligne, stop));
  inviteDe();
  return { page, inviteDe, entrer: () => ligne.focus() };
}
