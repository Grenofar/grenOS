// La page d'un serveur : ses onglets. Chacun rend un élément, et sait se
// rafraîchir (`maj`) quand un nouvel état arrive.
"use strict";

// Une jauge : le nom, la valeur, la barre. Orange à 80 %, rouge à 92 %.
function jauge(nom, icone, part, texte) {
  const p = Math.max(0, Math.min(1, part || 0));
  return el("div.jauge", el("div.jauge-tete", svg(icone), el("span", nom), el("b", texte)),
    el(`div.progression${p >= .92 ? ".rouge" : p >= .8 ? ".orange" : ""}`, el("i", { style: `width:${(p * 100).toFixed(1)}%` })));
}

function jauges(e) {
  const [mu, mt] = e.memoire;
  const d = e.disques[0];
  return [
    jauge("Processeur", "cpu", e.cpu, pourcent(e.cpu)),
    jauge("Mémoire", "ram", mu / mt, `${taille(mu)} sur ${taille(mt)}`),
    d && jauge("Disque", "disque", d.utilise / d.total, `${taille(d.utilise)} sur ${taille(d.total)}`),
  ];
}

function ongletApercu(s) {
  const n = el("div.sv-apercu");
  const maj = () => {
    const e = s.etat;
    if (!e) { n.replaceChildren(el("p.note", "Connexion…")); return; }
    const ligne = (nom, valeur) => valeur && el("div.ligne", el("span.nom", nom), el("span.valeur", valeur));
    n.replaceChildren(
      el("section.carte.sv-jauges", jauges(e), e.disques.slice(1).map((d) => jauge(d.point, "disque", d.utilise / d.total, `${taille(d.utilise)} sur ${taille(d.total)}`)),
        e.echange?.[1] > 0 && e.echange[0] > 0 && jauge("Mémoire d'échange", "ram", e.echange[0] / e.echange[1], `${taille(e.echange[0])} sur ${taille(e.echange[1])}`)),
      el("section.carte", el("h3", "La machine"), el("div.lignes",
        ligne("Système", e.systeme), ligne("Allumé depuis", duree(e.allume)), ligne("Processeur", e.processeur && `${e.processeur} · ${e.coeurs} cœur${e.coeurs > 1 ? "s" : ""}`),
        ligne("Température", e.temperature && `${Math.round(e.temperature)} °C`), ligne("Réseau", `reçoit ${taille(e.recu)}/s, envoie ${taille(e.envoye)}/s`), ligne("Adresses", e.adresses?.join(", ")), ligne("Noyau", e.noyau))),
      el("section.carte", el("h3", "Ce qui prend le plus de mémoire"), el("div.lignes", (e.gourmands || []).slice(0, 6).map(([nom, o]) => ligne(nom, taille(o))))),
    );
  };
  maj();
  return { page: n, maj };
}

// Une liste qu'on filtre en écrivant.
function recherche(aide, rappel) {
  const c = el("input.champ.recherche", { type: "search", placeholder: aide, "aria-label": aide, spellcheck: "false" });
  let t;
  c.addEventListener("input", () => { clearTimeout(t); t = setTimeout(() => rappel(c.value.trim().toLowerCase()), 150); });
  return c;
}

const sansAccent = (t) => t.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();

function ongletApplis(s) {
  const grille = el("div.sv-applis");
  let applis = null, mot = "", trouves = null;
  const agir = async (a, action) => {
    if (action === "enlever" && !await confirmer(`Enlever ${a.nom} ?`, "L'application s'en va. Ses données restent sur le serveur, sauf si elle les range avec elle-même.", "Enlever")) return;
    const bien = await travail(`${action === "enlever" ? "Enlever" : "Installer"} ${a.nom}`, s.id, "appli", { action, nom: a.slug });
    if (bien && action === "installer" && (a.apres || a.port)) {
      const d = dialogue(`${a.nom} est installé`, a.apres && el("p.sous", a.apres), el("div.cx-boutons",
        a.port && bouton("Ouvrir sa page", "page", () => { api.appeler("ouvrir_page", { id: s.id, port: a.port }).catch((e) => toast(e, true)); d.fermer(); }),
        bouton("Fermer", null, () => d.fermer(), ".principal")));
    }
    charger();
  };
  const carte = (a) => el("div.carte.sv-appli", el("div.sv-appli-tete", el("b", a.nom), a.installe && el("span.badge.ok", "Installée")), el("p.note", a.description),
    el("div.sv-appli-bas", a.installe && a.port && outil("Ouvrir sa page", "page", () => api.appeler("ouvrir_page", { id: s.id, port: a.port }).catch((e) => toast(e, true))),
      a.installe ? bouton("Enlever", null, () => agir(a, "enlever"), ".petit") : bouton("Installer", null, () => agir(a, "installer"), ".petit.principal")));
  const dessiner = () => {
    if (!applis) return;
    const m = sansAccent(mot);
    const v = applis.filter((a) => !m || sansAccent(`${a.nom} ${a.description} ${a.rayon} ${a.slug}`).includes(m));
    const rayons = [...new Set(v.map((a) => a.rayon))];
    grille.replaceChildren(...rayons.map((r) => el("section", el("h3", r), el("div.sv-grille", v.filter((a) => a.rayon === r).map(carte)))),
      ...(m ? [el("section", el("h3", "Dans tout Debian"), trouves ? (trouves.length ? el("div.sv-grille", trouves.map(carte)) : el("p.note", "Aucun paquet ne porte ce nom.")) : bouton(`Chercher « ${mot} »`, "loupe", async (e) => {
        const r = await occupe(e.currentTarget, () => api.appeler("demander", { id: s.id, op: "chercher", args: { mot } }));
        if (r) { const la = new Set(applis.flatMap((a) => a.paquets)); trouves = r.filter((x) => !la.has(x.slug)); dessiner(); }
      }))] : []));
  };
  const charger = async () => {
    try { applis = await api.appeler("demander", { id: s.id, op: "applis", args: {} }); trouves = null; dessiner(); } catch (e) { grille.replaceChildren(el("p.note", String(e))); }
  };
  grille.append(el("p.note", "Chargement…"));
  charger();
  return { page: el("div.sv-colonne", recherche("Chercher une application", (m) => { mot = m; trouves = null; dessiner(); }), grille) };
}

function ongletServices(s) {
  const liste = el("div.lignes.sv-services");
  let services = null, mot = "", tous = false;
  const agir = async (b, x, action) => {
    if (action === "arreter" && x.systeme && !await confirmer(`Arrêter ${x.nom} ?`, "C'est un service du système : sans lui, le serveur peut ne plus répondre.", "Arrêter quand même")) return;
    await occupe(b, () => api.appeler("demander", { id: s.id, op: "service", args: { nom: x.nom, action } }));
    charger();
  };
  const journal = async (x) => {
    const j = el("pre.journal.grand", "Lecture…");
    dialogue(`Journal de ${x.nom}`, j).boite.classList.add("large");
    try {
      const t = await api.appeler("demander", { id: s.id, op: "journal", args: { nom: x.nom } });
      j.textContent = propre(typeof t === "string" ? t : (t || []).join("\n")) || "Il n'a encore rien dit.";
      j.scrollTop = j.scrollHeight;
    } catch (e) { j.textContent = String(e); }
  };
  const dessiner = () => {
    if (!services) return;
    const v = services.filter((x) => (tous || !x.systeme || x.panne) && (!mot || sansAccent(`${x.nom} ${x.description}`).includes(sansAccent(mot))));
    liste.replaceChildren(...(v.length ? v.map((x) => {
      const auto = el("input.cx-inter", { type: "checkbox", title: "Le lancer au démarrage", "aria-label": `Lancer ${x.nom} au démarrage` });
      auto.checked = x.auto;
      auto.onchange = () => agir(auto, x, auto.checked ? "auto" : "manuel");
      const a = x.actif ? outil("Arrêter", "arreter", () => agir(a, x, "arreter")) : outil("Lancer", "lire", () => agir(a, x, "lancer"));
      const r = x.actif && outil("Relancer", "redemarrer", () => agir(r, x, "relancer"));
      return el("div.ligne", el(`span.point${x.panne ? ".rouge" : x.actif ? ".vert" : ""}`, { title: x.panne ? "En panne" : x.actif ? "En marche" : "Arrêté" }),
        el("div.sv-nom", el("span.nom", x.nom), el("div.detail", x.panne ? "En panne : son journal dit pourquoi." : x.description)),
        el("span.valeur.sv-gestes", outil("Lire son journal", "texte", () => journal(x)), r, a, x.reglable ? el("label.sv-auto", "Au démarrage", auto) : el("span.sv-auto")));
    }) : [el("p.note", mot ? "Aucun service ne porte ce nom." : "Aucune application n'a encore de service ici.")]));
  };
  const charger = async () => {
    try { services = await api.appeler("demander", { id: s.id, op: "services", args: {} }); dessiner(); } catch (e) { liste.replaceChildren(el("p.note", String(e))); }
  };
  const c = el("input.cx-inter", { type: "checkbox", onchange: (e) => { tous = e.target.checked; dessiner(); } });
  liste.append(el("p.note", "Chargement…"));
  charger();
  return { page: el("div.sv-colonne", el("div.sv-barre", recherche("Chercher un service", (m) => { mot = m; dessiner(); }), el("label.sv-auto", "Montrer ceux du système", c)), el("section.carte", liste)) };
}

// Le stockage d'un serveur, ou celui que plusieurs se partagent (`commun`) :
// les mêmes gestes, sur la même fenêtre.
function ongletStockage(s, commun = false) {
  let ici = "";
  const chemin = el("nav.sv-chemin", { "aria-label": "Dossier" });
  const liste = el("div.lignes");
  const avance = el("div.sv-avance");
  const vers = (n) => (ici ? `${ici}/${n}` : n);
  const demander = (op, args) => api.appeler("demander", { id: s.id, op, args: { ...args, commun } });
  async function aller(d) {
    let v;
    try { v = await demander("stockage", { chemin: d }); } catch (e) { toast(e, true); if (d && d !== ici) return; if (d) return aller(""); liste.replaceChildren(el("p.note", String(e))); return; }
    ici = d;
    const morceaux = d ? d.split("/") : [];
    chemin.replaceChildren(el("button", { onclick: () => aller("") }, "Stockage"), ...morceaux.flatMap((m, i) => [el("span", "/"), el("button", { onclick: () => aller(morceaux.slice(0, i + 1).join("/")) }, m)]));
    liste.replaceChildren(...(v.length ? v.map((f) => {
      const p = vers(f.nom);
      const nom = el("button.sv-fichier", { onclick: () => (f.dossier ? aller(p) : prendre(p)) }, el("span.nom", f.nom), el("div.detail", f.dossier ? "Dossier" : `${taille(f.taille)} · ${new Date(f.date * 1000).toLocaleDateString("fr-FR", { day: "numeric", month: "long", year: "numeric" })}`));
      return el("div.ligne", el("span.icone", svg(f.dossier ? "dossier" : "fichier")), nom, el("span.valeur.sv-gestes",
        commun && !f.dossier && outil("Où est-il ?", "loupe", () => montrerOu(f.nom, p)),
        !f.dossier && outil("Télécharger", "prendre", () => prendre(p)),
        outil("Renommer", "crayon", async () => {
          const n = await saisir(`Renommer « ${f.nom} »`, f.nom, "Renommer");
          if (n && n !== f.nom) { if (n.includes("/")) return toast("Un nom ne contient pas de « / ».", true); try { await demander("renommer", { de: p, vers: vers(n) }); } catch (e) { toast(e, true); } aller(ici); }
        }),
        outil("Supprimer", "poubelle", async () => {
          if (!await confirmer(`Supprimer « ${f.nom} » ?`, f.dossier ? `Le dossier et tout ce qu'il contient seront effacés ${commun ? "de tous les serveurs" : "du serveur"}, sans corbeille.` : `Il sera effacé ${commun ? "de tous les serveurs" : "du serveur"}, sans corbeille.`, "Supprimer")) return;
          try { await demander("effacer", { chemin: p }); } catch (e) { toast(e, true); }
          aller(ici);
        })));
    }) : [el("div.vide", svg("dossier"), el("p", "Ce dossier est vide."), el("p.note", "Lâche des fichiers sur la fenêtre pour les ranger ici."))]));
  }
  // La barre d'un transfert, sous le chemin.
  function suivi() {
    const t = el("span"), b = el("i");
    const n = el("div.sv-transfert", t, el("div.progression", b));
    avance.append(n);
    const cle = flux((m) => { t.textContent = m.total > 1 ? `${m.nom} (${m.rang} sur ${m.total})` : m.nom; b.style.width = `${m.part * 100}%`; });
    return { cle, fini: () => { FLUX.delete(cle); n.remove(); } };
  }
  async function envoyer(chemins = null) {
    const x = suivi(), d = ici;
    try {
      const n = await api.appeler("envoyer", { id: s.id, dossier: d, chemins, commun, cle: x.cle });
      if (n) toast(commun ? (n > 1 ? `${n} fichiers rangés.` : "C'est rangé.") : n > 1 ? `${n} fichiers rangés sur ${s.nom}.` : `C'est rangé sur ${s.nom}.`);
    } catch (e) { toast(e, true); }
    x.fini();
    if (ici === d) aller(ici);
  }
  async function prendre(p) {
    const x = suivi();
    try {
      const n = await api.appeler("prendre", { id: s.id, chemin: p, commun, cle: x.cle });
      toast(`« ${n} » est dans tes Téléchargements.`);
    } catch (e) { toast(e, true); }
    x.fini();
  }
  liste.append(el("p.note", "Chargement…"));
  aller("");
  return {
    lacher: envoyer,
    page: el("div.sv-colonne", el("div.sv-barre", chemin,
      bouton("Nouveau dossier", "dossier", async () => {
        const n = await saisir("Nouveau dossier", "", "Créer");
        if (!n) return;
        if (n.includes("/")) return toast("Un nom ne contient pas de « / ».", true);
        try { await demander("creer", { chemin: vers(n) }); } catch (e) { toast(e, true); }
        aller(ici);
      }, ".petit"),
      bouton("Envoyer des fichiers", "envoyer", () => envoyer(), ".petit.principal")), avance, el("section.carte", liste)),
  };
}

function ongletMaj(s, rafraichir) {
  const n = el("section.carte.sv-maj");
  const maj = () => {
    const e = s.etat;
    if (!e) return;
    const k = e.maj;
    n.replaceChildren(el("span.sv-rond", svg(k ? "maj" : "coche")), el("h3", k == null ? "Pas encore vérifié" : k ? `${k} mise${k > 1 ? "s" : ""} à jour` : "Tout est à jour"),
      el("p.note", e.redemarrer ? "Un redémarrage est nécessaire pour finir la dernière mise à jour." : e.os_serveur ? "Celles de grenOS Serveur et de Debian, ensemble. Elles ne touchent ni à grenOS ni à la Console." : "Celles de ce système."),
      el("div.cx-boutons", bouton("Vérifier", "loupe", async () => { await travail("Chercher les mises à jour", s.id, "appli", { action: "verifier" }); rafraichir(); }),
        bouton("Tout mettre à jour", "maj", async () => { await travail(`Mettre à jour ${s.nom}`, s.id, "appli", { action: "maj" }); rafraichir(); }, k ? ".principal" : ""),
        e.redemarrer && !e.conteneur && bouton("Redémarrer", "redemarrer", () => alimentation(s, "redemarrer"))));
  };
  maj();
  return { page: n, maj };
}

async function alimentation(s, action) {
  const r = action === "redemarrer";
  if (!await confirmer(`${r ? "Redémarrer" : "Éteindre"} ${s.nom} ?`, r ? "Ce qu'il fait tourner s'arrête une minute, le temps qu'il revienne." : "Tu ne pourras pas le rallumer d'ici : il faudra appuyer sur son bouton.", r ? "Redémarrer" : "Éteindre")) return;
  try {
    await api.appeler("demander", { id: s.id, op: "alimentation", args: { action } });
    toast(r ? `${s.nom} redémarre.` : `${s.nom} s'éteint.`);
  } catch (e) { toast(e, true); }
}
