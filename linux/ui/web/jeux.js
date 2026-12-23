// Jeux : la carte graphique, GameMode, les outils pour jouer, et les jeux
// demandés avec la vérité sur chacun. Promettre qu'un jeu tourne alors que son
// éditeur refuse Linux ferait perdre une soirée à quelqu'un.
"use strict";
(function () {
  const { api, el, svg, habiller, aurore, pret, installer } = window.grenos;
  const D = {};
  let v = null;
  const nombre = (x, d = 1) => Number(x).toFixed(d).replace(".", ",");

  function dire(t) { D.dire.textContent = t || ""; }
  const ouvrir = (cle) => api.appeler("jeux_ouvrir", { cle }).catch((e) => dire(String(e)));

  async function poser(nom, source, identifiant) {
    await installer({ nom, source, identifiant });
    charger();
  }

  function ligne(nom, valeur) { return el("div.jx-ligne", el("span", nom), el("span.note", valeur)); }
  function section(t) { return el("div.etiquette.jx-section", t); }
  function bouton(texte, genre, rappel) { return el(`button.bouton.petit${genre ? "." + genre : ""}`, { onclick: rappel }, texte); }

  function carteGraphique() {
    const c = el("section.carte.verre.jx-bloc",
      ligne("Carte", v.carte), ligne("Pilote en cours", v.pilote),
      ligne("3D (Vulkan)", v.vulkan ? v.vulkan_detail : "aucune"));
    if (v.pilote_conseil) c.append(el("p.note", v.pilote_conseil));
    if (v.pilote_paquet) c.append(bouton("Installer le pilote NVIDIA", "principal", async () => {
      poser("Pilote NVIDIA", "apt", await api.appeler("jeux_paquet_nvidia"));
    }));
    return c;
  }

  function carteGamemode() {
    const c = el("section.carte.verre.jx-bloc",
      ligne("GameMode", v.gamemode_pose ? "installé" : "absent"),
      ligne("Priorité accordée à ce compte", v.gamemode_arme ? "oui" : (v.gamemode_pose ? "pas encore" : "—")));
    let note;
    if (v.gamemode_pose && v.gamemode_arme) note = "Un jeu lancé par GameMode passe devant le reste : priorité processeur, priorité disque, et l'écran ne s'éteint plus pendant qu'on joue à la manette.";
    else if (v.gamemode_pose) note = "Tout est en place sauf une chose : ce compte vient d'être ajouté au groupe « gamemode », et cela ne prend effet qu'au prochain démarrage. Jusque-là GameMode tournera sans pouvoir changer la priorité.";
    else note = "GameMode n'est pas sur cette machine. Sans lui, un jeu est traité comme n'importe quel programme.";
    c.append(el("p.note", note));
    if (v.gamemode_pose) {
      // L'option vit dans le compte Steam de la personne : on l'écrit, elle la colle.
      c.append(el("p.note", "Dans Steam : clic droit sur un jeu → Propriétés → Options de lancement, et colle ceci"),
        el("input.champ.mono.jx-option", { value: v.option_steam, readonly: true, onfocus: (e) => e.target.select() }));
    }
    return c;
  }

  function outil(o) {
    return el("section.carte.verre.jx-outil",
      el("div", el("strong", o.nom), el("p.note", o.note)),
      o.installe ? el("span.jx-marche", "Installé") : bouton("Installer", "principal", () => poser(o.nom, o.source, o.identifiant)));
  }

  function carteJeu(j) {
    // Fortnite « fonctionne », mais pas sur un PC sans 3D ou au TPM trop ancien.
    const ici = j.etat === "marche" && !(j.action === "epic-eac" && (!v.vulkan || (v.anti_triche || {}).tpm_ancien));
    const c = el("section.carte.verre.jx-jeu",
      el("div.jx-entete", el("strong", j.nom),
        el(`span.${ici ? "jx-marche" : "jx-nuage"}`, ici ? "fonctionne" : "en nuage")),
      el("p.note", j.note));
    const rangee = (...e) => el("div.jx-rangee", ...e);
    if (j.action === "steam") {
      c.append(v.heroic_pose
        ? rangee(bouton("Ouvrir Epic (gratuit)", "principal", () => ouvrir("heroic")),
          el("span.note", "Heroic est installé. Dedans : connexion Epic, puis Rocket League s'ajoute à ta bibliothèque — il est gratuit."))
        : rangee(bouton("Installer Epic et jouer", "principal", () => {
          dire("Heroic arrive : c'est lui qui ouvre Epic sous Linux. Connecte-toi ensuite avec ton compte Epic — Rocket League y est gratuit.");
          poser("Heroic", "flatpak", v.heroic);
        }), bouton("Voir la fiche Epic", "discret", () => ouvrir("epic"))));
      c.append(el("ol.jx-pas",
        el("li", "Ouvre Heroic et connecte-toi avec ton compte Epic."),
        el("li", "Récupère Rocket League : il est gratuit, un clic suffit."),
        el("li", "Au premier lancement, laisse Heroic télécharger son moteur (Proton-GE) — c'est lui qui fait tourner le jeu, et l'anti-triche l'accepte sous Linux depuis avril 2026.")));
      c.append(el("p.note", "Si tu l'avais déjà sur Steam avant 2020"));
      c.append(v.rocket_prete
        ? rangee(bouton("Jouer", "principal", () => ouvrir("rocket")), el("span.note", "Proton Experimental est réglé pour ce jeu."))
        : rangee(bouton("Préparer et jouer", "principal", preparerRocket), bouton("Ouvrir la fiche", "discret", () => ouvrir("rocket"))));
    } else if (j.action === "flatpak") {
      if (!v.vulkan) c.append(el("p.note", "Cette machine n'a pas Vulkan : Sober retombera de lui-même sur OpenGL, et Roblox sera plus lent."));
      c.append(v.roblox_pose
        ? rangee(bouton("Jouer", "principal", () => ouvrir("roblox")), el("span.note", "Sober est installé."))
        : rangee(bouton("Installer et jouer", "principal", () => poser(j.nom, "flatpak", j.identifiant)),
          bouton("Ouvrir le site", "discret", () => ouvrir("roblox-site"))));
    } else if (j.action === "epic-eac") {
      carteFortnite(c, rangee);
    } else {
      c.append(v.fortnite_pose
        ? rangee(bouton("Ouvrir Fortnite", "principal", () => ouvrir("fortnite")))
        : rangee(bouton("Installer Fortnite en nuage", "principal", poserFortnite)));
    }
    return c;
  }

  // Fortnite par le lanceur Epic : ce que l'anti-triche exige, coché ligne à ligne,
  // puis le seul geste qui manque. Le BIOS ne se règle pas d'ici : on le dit.
  function carteFortnite(c, rangee) {
    const a = v.anti_triche || {};
    const nuage = (texte, style = "discret") => c.append(el("p.note", texte),
      v.fortnite_pose
        ? rangee(bouton("Jouer en nuage", style, () => ouvrir("fortnite")))
        : rangee(bouton("Installer Fortnite en nuage", style, poserFortnite)));
    // Sans 3D, le jeu ne démarrerait pas : on ne propose que le nuage.
    if (!v.vulkan) { nuage("Cette carte graphique n'a pas de 3D (Vulkan) : Fortnite ne peut pas tourner sur ce PC. Il se joue en nuage, gratuitement."); return; }
    // Une puce TPM 1.2 ne devient pas une 2.0 : on le dit avant de faire régler
    // le démarrage et le BIOS pour rien. Seule issue : le TPM du processeur.
    if (a.tpm_ancien) {
      c.append(el("p.note", "L'anti-triche de Fortnite exige un TPM 2.0. La puce de ce PC est en version 1.2, et aucun réglage ne la fait passer en 2.0 : Fortnite ne peut sans doute pas tourner ici."));
      nuage("Il se joue en nuage, gratuitement, sans TPM ni réglage.", "principal");
      c.append(el("p.note", "Une exception : un PC de 2016 ou plus récent peut avoir un second TPM dans son processeur. Cherche « PTT » (Intel) ou « fTPM » (AMD) dans le BIOS. Si tu ne trouves ni l'un ni l'autre, ce PC n'en a pas."),
        rangee(bouton("Redémarrer dans le BIOS", "discret", redemarrerBios),
          el("span.note", "Enregistre ton travail : le PC redémarre tout de suite.")));
      return;
    }
    const coche = (ok, texte) => el("li", `${ok ? "✓" : "✗"} ${texte}`);
    c.append(el("ul.jx-pas",
      coche(a.secure_boot, "Secure Boot allumé (BIOS)"),
      coche(a.tpm, "TPM 2.0 allumé (BIOS : « Intel Platform Trust Technology » ou « PTT » chez Intel, « fTPM » chez AMD)"),
      coche(a.iommu_bios, "IOMMU allumé (BIOS : « VT-d » chez Intel, « AMD-Vi » ou « IOMMU » chez AMD)"),
      coche(a.service, "Service d'Easy Anti-Cheat"),
      coche(a.demarrage && !a.redemarrer, "Réglages de démarrage pris en compte"),
      coche(!a.cle_grenos, "Pas de clé faite maison dans le Secure Boot")));
    const bios = !a.secure_boot || !a.tpm || !a.iommu_bios;
    // La clé « grenOS - signature des modules » (l'ancien pilote compilé ici) :
    // Epic la refuse. On ne la retire que si aucun pilote chargé n'en dépend.
    const cleARetirer = a.cle_grenos && !a.cle_utile && !a.cle_retrait;
    if (a.cle_retrait) {
      c.append(el("p.note", `Redémarre : un écran bleu apparaît. Choisis « Delete MOK », puis « Continue », « Yes », tape le code ${a.code || "affiché lors de la préparation"} et choisis « Reboot ».`));
    } else if (a.cle_grenos && a.cle_utile) {
      c.append(el("p.note", "Un pilote de ce PC dépend encore de la clé de grenOS : la retirer l'empêcherait de démarrer. Installe d'abord le pilote NVIDIA signé (carte graphique, ci-dessus)."));
    }
    if (!a.service || !a.demarrage || cleARetirer) {
      c.append(rangee(bouton("Préparer Fortnite", "principal", preparerFortnite),
        el("span.note", "Ton mot de passe sera demandé : ça touche au démarrage.")));
    } else if (a.redemarrer || !a.iommu) {
      c.append(el("p.note", bios
        ? "Il reste le BIOS : au redémarrage, entre dans le BIOS (Suppr ou F2) et allume ce qui est coché ✗ ci-dessus, puis démarre grenOS."
        : "Tout est posé : redémarre une fois, et Fortnite passera l'anti-triche."));
    } else {
      c.append(v.epic_pose
        ? rangee(bouton("Jouer", "principal", () => ouvrir("fortnite-jouer")),
          bouton("Ouvrir le lanceur Epic", "discret", () => ouvrir("epic-lanceur")),
          el("span.note", "La première fois : connecte-toi dans le lanceur Epic et installe Fortnite (« Parcourir » pour choisir un autre disque)."))
        : rangee(bouton("Installer le lanceur Epic", "principal", () => poser("Lanceur Epic Games", "apt", "epic-games-launcher")),
          el("span.note", "Le lanceur officiel d'Epic : Fortnite ne passe l'anti-triche que par lui.")));
    }
    if (bios && a.service && a.demarrage) {
      if (!a.secure_boot) c.append(el("p.note", a.sans_cles
        ? "Le BIOS de ce PC n'a aucune clé Secure Boot. Dedans : éteins « CSM », choisis « Install Default Secure Boot Keys » (les clés d'usine), puis allume Secure Boot."
        : "Si Secure Boot refuse de s'allumer dans le BIOS : éteins d'abord « CSM » (l'ancien mode de démarrage)."));
      c.append(el("p.note", "Sans ce qui manque dans le BIOS, l'anti-triche refusera de démarrer : aucun réglage de grenOS ne peut le remplacer."),
        rangee(bouton("Redémarrer dans le BIOS", "principal", redemarrerBios),
          el("span.note", "Enregistre ton travail : le PC redémarre tout de suite. Dans le BIOS, F10 enregistre et repart.")));
    }
    // Le remède quand il se ferme au chargement, sans devoir l'ouvrir.
    if (v.fortnite_mode === "dx12" || v.fortnite_mode === "performance") {
      const perf = v.fortnite_mode === "performance";
      c.append(el("p.note", perf ? "Fortnite est en mode Performance, le plus sûr." : "Fortnite se ferme au chargement, ou en pleine partie ? Passe-le en mode Performance."),
        rangee(bouton(perf ? "Remettre DirectX 12" : "Mode Performance", "discret", () => modeFortnite(perf ? "dx12" : "performance")),
          bouton("Aide Fortnite", "discret", () => ouvrir("fortnite-aide"))));
    }
    nuage("En attendant, ou si ta machine n'a pas tout cela");
  }

  async function modeFortnite(mode) {
    try { dire(await api.appeler("jeux_fortnite_mode", { mode })); } catch (e) { dire(String(e)); }
    charger();
  }

  async function redemarrerBios() {
    try { await api.appeler("jeux_redemarrer_bios"); }
    catch (e) {
      dire(String(e) === "annule" ? "Rien n'a été changé : la demande de mot de passe a été fermée."
        : "Ce PC ne sait pas entrer tout seul dans son BIOS : redémarre et appuie sur Suppr ou F2 dès le premier écran.");
    }
  }

  async function preparerFortnite() {
    dire("Préparation de l'anti-triche : téléchargement du service chez Epic, puis réglage du démarrage…");
    try {
      await api.appeler("jeux_preparer_fortnite");
      dire("C'est posé. Redémarre une fois pour que les réglages de démarrage s'appliquent.");
    } catch (e) {
      dire(String(e) === "annule" ? "Rien n'a été changé : la demande de mot de passe a été fermée." : `La préparation a échoué : ${e}`);
    }
    charger();
  }

  // Chaque refus dit quoi faire ensuite : « ça n'a pas marché » n'est pas une réponse.
  async function preparerRocket() {
    const manque = await api.appeler("jeux_preparer_rocket");
    if (manque === "steam") {
      dire("Steam n'est pas là : il arrive, puis relance « Préparer et jouer ».");
      poser("Steam", "flatpak", "com.valvesoftware.Steam");
    } else if (manque === "jamais") {
      dire("Lance Steam une fois et connecte-toi : il écrit sa configuration à ce moment-là, et c'est elle qu'il faut régler. Reviens ensuite ici.");
    } else if (manque === "ouvert") {
      dire("Ferme Steam d'abord : il réécrit sa configuration en se fermant, et effacerait le réglage.");
    } else if (manque === "illisible") {
      dire("La configuration de Steam n'a pas la forme attendue. Rien n'a été modifié. Dans Steam : Rocket League → Propriétés → Compatibilité → Proton Experimental.");
    } else {
      dire("Proton Experimental est réglé pour Rocket League. Steam le téléchargera au premier lancement.");
      charger();
    }
  }

  async function poserFortnite() {
    const manque = await api.appeler("jeux_poser_fortnite");
    if (manque === "chromium") {
      dire("Il faut d'abord un navigateur Chromium : le service de Microsoft refuse Firefox. Installation en cours…");
      poser("Chromium", "apt", "chromium");
      return;
    }
    dire("Fortnite est posé sur le bureau et dans le menu. Il s'ouvre comme une application, sans barre d'adresse.");
    charger();
  }

  async function charger() {
    try { v = await api.appeler("jeux_vue"); } catch (e) { D.corps.replaceChildren(el("p.note", `La machine n'a pas pu être lue : ${e}`)); return; }
    if (!v) return;
    D.sous.textContent = `${v.coeurs} cœurs, ${nombre(v.memoire)} Go de mémoire.`;
    D.corps.replaceChildren(...[
      v.virtuelle ? el("section.jx-avertissement", el("div.etiquette", "À lire avant de commencer"),
        el("p", "Cette machine est virtuelle : elle n'a pas de vraie carte graphique, et aucun jeu récent n'y tournera. Pour jouer, installe grenOS sur le disque de ton ordinateur — c'est la seule façon d'avoir la 3D.")) : null,
      section("Carte graphique"), carteGraphique(),
      section("La priorité donnée au jeu"), carteGamemode(),
      section("Pour jouer"), ...v.outils.map(outil),
      section("Les jeux que tu as demandés"), ...v.jeux.map(carteJeu)].filter(Boolean));
  }

  (async function () {
    habiller(await api.appeler("apparence"));
    document.body.append(aurore());
    D.sous = el("small.note", "Lecture de la machine…");
    D.corps = el("div.jx-corps", el("p.note", "On interroge la carte graphique — quelques secondes au plus."));
    D.dire = el("p.jx-dire");
    document.body.append(el("div.page-jeux",
      el("header.tete", el("div.logo", svg("manette")), el("div", el("h1", "Jeux"), D.sous)),
      D.dire, D.corps));
    pret();
    charger();
  })();
})();
