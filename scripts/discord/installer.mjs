#!/usr/bin/env node
// Monte le serveur Discord de grenOS d'un coup, par l'API, avec le jeton du bot :
// rôles, salons, mode Communauté, questionnaire d'accueil (Onboarding),
// AutoMod, règles, icône et commandes du bot.
//
//   node --env-file=.env.discord scripts/discord/installer.mjs
//
// .env.discord (ignoré par Git) contient une seule ligne : DISCORD_TOKEN=...
// Le script ne tourne que sur un serveur neuf (2 membres au plus : toi et le
// bot), parce qu'il efface les salons et rôles existants avant de tout créer.
import { readFileSync } from "node:fs";

const JETON = process.env.DISCORD_TOKEN;
const NOM_SERVEUR = process.env.DISCORD_SERVEUR ?? "grenOS";
if (!JETON) {
  console.error("DISCORD_TOKEN manque : mets-le dans .env.discord");
  process.exit(1);
}

const API = "https://discord.com/api/v10";
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

async function api(methode, chemin, corps) {
  for (;;) {
    const r = await fetch(API + chemin, {
      method: methode,
      headers: {
        Authorization: `Bot ${JETON}`,
        "Content-Type": "application/json",
        "User-Agent": "DiscordBot (https://github.com/Grenofar/grenOS, 1.0)",
      },
      body: corps === undefined ? undefined : JSON.stringify(corps),
    });
    if (r.status === 429) {
      const { retry_after } = await r.json();
      await pause((retry_after ?? 1) * 1000 + 250);
      continue;
    }
    if (r.status === 204) return null;
    const json = await r.json().catch(() => null);
    if (!r.ok) {
      throw new Error(`${methode} ${chemin} → ${r.status} ${JSON.stringify(json)}`);
    }
    return json;
  }
}

// Permissions (bits Discord)
const P = {
  voir: 1n << 10n,
  ecrire: 1n << 11n,
  ecrireFils: 1n << 38n,
  creerFils: 1n << 35n,
  reagir: 1n << 6n,
};
const s = (n) => n.toString();

// Identifiants pour les questions d'accueil nouvelles : des « snowflakes » uniques.
let compteur = 0n;
const nouvelId = () =>
  s(((BigInt(Date.now()) - 1420070400000n) << 22n) + compteur++);

// ---------------------------------------------------------------------------

const app = await api("GET", "/applications/@me");
const serveurs = await api("GET", "/users/@me/guilds");
const cible = serveurs.find((g) => g.name === NOM_SERVEUR);
if (!cible) {
  console.error(`Le bot n'est pas sur un serveur nommé « ${NOM_SERVEUR} ».`);
  process.exit(1);
}
const G = cible.id;
const serveur = await api("GET", `/guilds/${G}?with_counts=true`);
if (serveur.approximate_member_count > 2) {
  console.error(
    `« ${NOM_SERVEUR} » a déjà ${serveur.approximate_member_count} membres : ` +
      "je ne touche pas à un serveur habité.",
  );
  process.exit(1);
}
const TOUS = G; // le rôle @everyone a l'identifiant du serveur
console.log(`Serveur ${serveur.name} (${G}), bot ${app.name}, clé publique ${app.verify_key}`);

// Le logo de grenOS, sur le serveur, l'application et le bot
const icone = readFileSync(new URL("./logo.png", import.meta.url));
const logo = `data:image/png;base64,${icone.toString("base64")}`;
await api("PATCH", "/applications/@me", {
  icon: logo,
  description:
    "Le bot de grenOS : /telecharger, /nouveautes, /aide, /grenos. https://grenos.vercel.app",
});
await api("PATCH", "/users/@me", { avatar: logo });
console.log("Logo posé sur l'application et le bot");

// 1. Table rase ---------------------------------------------------------------
// Sur une seconde passe, le mode Communauté protège ses salons : on le coupe
// le temps de tout effacer, l'étape 3 le rallume.
if (serveur.features.includes("COMMUNITY")) {
  await api("PUT", `/guilds/${G}/onboarding`, { enabled: false, prompts: [], default_channel_ids: [], mode: 0 }).catch(() => {});
  await api("PATCH", `/guilds/${G}`, {
    features: serveur.features.filter((f) => f !== "COMMUNITY"),
  });
}
for (const r of await api("GET", `/guilds/${G}/auto-moderation/rules`)) {
  await api("DELETE", `/guilds/${G}/auto-moderation/rules/${r.id}`);
}
for (const c of await api("GET", `/guilds/${G}/channels`)) {
  await api("DELETE", `/channels/${c.id}`);
}
for (const r of await api("GET", `/guilds/${G}/roles`)) {
  if (r.id !== TOUS && !r.managed) await api("DELETE", `/guilds/${G}/roles/${r.id}`);
}
console.log("Salons et rôles par défaut effacés");

// 2. Rôles ------------------------------------------------------------------
const roles = {};
async function role(cle, name, color, hoist = false) {
  roles[cle] = (await api("POST", `/guilds/${G}/roles`, {
    name, color, hoist, mentionable: false, permissions: "0",
  })).id;
}
// Créés du plus haut au plus bas dans la liste des membres
await role("modo", "🛡️ Modération", 0x6d5ff0, true);
await role("contrib", "⭐ Contributeur", 0xf59e0b, true);
await role("dev", "🛠️ Développeur", 0xa855f7, true);
await role("beta", "🧪 Testeur bêta", 0xeab308);
await role("joueur", "🎮 Joueur", 0xf97316);
await role("debutant", "🌱 Découvre Linux", 0x14b8a6);
await role("fr", "🇫🇷 Français", 0x3b82f6);
await role("en", "🇬🇧 English", 0x22c55e);
await role("nvidia", "🟩 NVIDIA", 0x76b900);
await role("amd", "🟥 AMD", 0xed1c24);
await role("intel", "🟦 Intel", 0x0071c5);
await role("pingAnnonces", "🔔 Annonces", 0x94a3b8);
await role("pingNouveautes", "🔔 Nouveautés", 0x94a3b8);
await role("pingBeta", "🔔 Bêta", 0x94a3b8);
console.log("Rôles créés");

// 3. Salons -----------------------------------------------------------------
const salons = {};
const LECTURE = s(P.ecrire | P.creerFils | P.ecrireFils);
const lectureSeule = [{ id: TOUS, type: 0, deny: LECTURE }];
// Forum de guides : seule la modération ouvre un sujet, tout le monde répond
const guidesPerm = [
  { id: TOUS, type: 0, deny: s(P.ecrire | P.creerFils), allow: s(P.ecrireFils) },
];
const reserve = (...cles) => [
  { id: TOUS, type: 0, deny: s(P.voir) },
  ...cles.map((c) => ({ id: roles[c], type: 0, allow: s(P.voir) })),
];

async function salon(cle, corps) {
  const c = await api("POST", `/guilds/${G}/channels`, corps);
  if (cle) salons[cle] = c.id;
  return c.id;
}
const categorie = (name, permission_overwrites) =>
  salon(null, { name, type: 4, permission_overwrites });
const texte = (cle, name, parent_id, topic, extra = {}) =>
  salon(cle, { name, type: 0, parent_id, topic, ...extra });

// Le mode Communauté exige un salon de règles et un salon pour les annonces
// de Discord avant tout le reste ; annonces et forums n'existent qu'ensuite.
const bienvenue = await categorie("━━ 📌 BIENVENUE ━━");
await texte("regles", "📜│règles", bienvenue,
  "Les règles du serveur. / Server rules.", { permission_overwrites: lectureSeule });
const staff = await categorie("━━ 🔒 STAFF ━━", reserve("modo"));
await texte("mods", "🔒│modération", staff, "Entre modérateurs.");
await texte("logs", "📋│journal", staff, "Alertes de l'AutoMod et de Discord.");

await api("PATCH", `/guilds/${G}`, {
  features: [...new Set([...(serveur.features ?? []).filter((f) => f !== "COMMUNITY"), "COMMUNITY"])],
  verification_level: 1, // adresse e-mail vérifiée
  explicit_content_filter: 2, // analyse les images de tout le monde
  default_message_notifications: 1, // seulement les mentions
  rules_channel_id: salons.regles,
  public_updates_channel_id: salons.logs,
  safety_alerts_channel_id: salons.logs,
  preferred_locale: "fr",
  description:
    "La communauté de grenOS, un système Linux gratuit basé sur Debian : aide, nouveautés, captures et idées.",
  icon: logo,
});
console.log("Mode Communauté activé");

await salon("annonces", {
  name: "📢│annonces", type: 5, parent_id: bienvenue,
  topic: "Les grandes nouvelles de grenOS : nouvelles versions, événements.",
  permission_overwrites: lectureSeule,
});
await salon("nouveautes", {
  name: "✨│nouveautés", type: 5, parent_id: bienvenue,
  topic: "Chaque nouveauté et correctif de grenOS, au fil de l'eau. Tape /nouveautes pour les dernières.",
  permission_overwrites: lectureSeule,
});
await salon("guides", {
  name: "📚│guides", type: 15, parent_id: bienvenue,
  topic: "Les guides de grenOS : installer, bien démarrer, jouer. Pose tes questions en réponse.",
  permission_overwrites: guidesPerm,
  available_tags: [
    { name: "Installation", emoji_name: "💿" },
    { name: "Premiers pas", emoji_name: "🌱" },
    { name: "Jeux", emoji_name: "🎮" },
  ],
});
await texte("arrivees", "👋│arrivées", bienvenue, "Dis bonjour aux nouveaux !");

const communaute = await categorie("━━ 💬 COMMUNAUTÉ ━━");
await texte("general", "💬│général", communaute, "On parle de grenOS, de Linux et du reste.");
await texte("presentations", "🙋│présentations", communaute,
  "Présente-toi : d'où tu viens, ton PC, ce que tu fais avec grenOS.",
  { rate_limit_per_user: 300 });
await texte("captures", "🖼️│captures", communaute,
  "Montre ton bureau grenOS ! Captures et vidéos seulement, discute en fil.",
  { rate_limit_per_user: 30 });
await texte("hors-sujet", "🎲│hors-sujet", communaute, "Tout ce qui n'a rien à voir avec grenOS.");

const linux = await categorie("━━ 🐧 LINUX & GRENOS ━━");
await texte("linux", "🐧│linux", linux, "Linux en général : distributions, logiciels libres, actualité.");
await texte("setups", "💻│setups", linux, "Ton matériel, ton PC, tes périphériques : montre et compare.");
await texte("applications", "📦│applications", linux,
  "Les applications que tu recommandes sur grenOS, et comment les installer.");
await salon("idees", {
  name: "💡│idées", type: 15, parent_id: linux,
  topic: "Une idée pour grenOS ? Un sujet par idée. Vote avec 👍.",
  default_reaction_emoji: { emoji_name: "👍" },
  available_tags: [
    { name: "Bureau", emoji_name: "🖥️" },
    { name: "Applications", emoji_name: "📦" },
    { name: "Jeux", emoji_name: "🎮" },
    { name: "Site", emoji_name: "🌐" },
    { name: "Acceptée", emoji_name: "✅", moderated: true },
    { name: "Refusée", emoji_name: "❌", moderated: true },
  ],
});

const support = await categorie("━━ 🆘 SUPPORT ━━");
await salon("aide", {
  name: "🆘│aide", type: 15, parent_id: support,
  topic:
    "Un sujet par problème. Donne ton matériel, ce que tu as fait et ce qui s'est passé, avec une capture si possible.",
  default_sort_order: 0,
  available_tags: [
    { name: "Installation", emoji_name: "💿" },
    { name: "Pilotes", emoji_name: "🔌" },
    { name: "Jeux", emoji_name: "🎮" },
    { name: "Applications", emoji_name: "📦" },
    { name: "Wi-Fi / réseau", emoji_name: "📶" },
    { name: "Résolu", emoji_name: "✅" },
  ],
});
await salon("bugs", {
  name: "🐛│bugs", type: 15, parent_id: support,
  topic: "Un bug ? Un sujet par bug : ce que tu faisais, ce qui s'est passé, ce que tu attendais.",
  available_tags: [
    { name: "Bureau", emoji_name: "🖥️" },
    { name: "GrenShell", emoji_name: "⌨️" },
    { name: "GrenLaunch", emoji_name: "🎮" },
    { name: "Mises à jour", emoji_name: "🔄" },
    { name: "Corrigé", emoji_name: "✅", moderated: true },
  ],
});

const jeux = await categorie("━━ 🎮 JEUX ━━", reserve("joueur"));
await texte("jeux", "🎮│jeux", jeux, "À quoi tu joues sur grenOS ?");
await texte("grenlaunch", "🚀│grenlaunch", jeux,
  "GrenLaunch, Steam, Heroic, jeux en nuage : astuces et compatibilité.");
await texte("cherche-joueurs", "🤝│cherche-joueurs", jeux, "Trouve des gens avec qui jouer.");

const beta = await categorie("━━ 🧪 BÊTA ━━", reserve("beta"));
await texte("beta-tests", "🧪│bêta-tests", beta,
  "Les images bêta de grenos.vercel.app/beta : ce qui marche, ce qui casse.");
await texte("retours-beta", "📝│retours-bêta", beta, "Un retour précis sur une version bêta ? C'est ici.");

const dev = await categorie("━━ 🛠️ DÉVELOPPEMENT ━━", reserve("dev"));
await texte("dev", "🛠️│dev", dev, "Le code de grenOS : github.com/Grenofar/grenOS");
await texte("agents-ia", "🤖│agents-ia", dev,
  "Les agents IA qui fabriquent grenOS : comment ils travaillent, ce qu'ils font.");
await texte("github", "🔀│github", dev, "Les commits et versions de GitHub.",
  { permission_overwrites: [
    { id: TOUS, type: 0, deny: s(P.voir | P.ecrire) },
    { id: roles.dev, type: 0, allow: s(P.voir) },
  ] });

const english = await categorie("━━ 🌍 ENGLISH ━━", reserve("en"));
await texte("english", "🌍│english", english,
  "Chat in English about grenOS. Help questions go to the 🆘│aide forum, English is fine there.");

const vocal = await categorie("━━ 🔊 VOCAL ━━");
await salon("vocal", { name: "🔊│Discussion", type: 2, parent_id: vocal });
await salon("vocal-aide", { name: "🆘│Aide en vocal", type: 2, parent_id: vocal });
await salon("vocal-jeux", {
  name: "🎮│Jeux", type: 2, parent_id: vocal, permission_overwrites: reserve("joueur"),
});
await salon("afk", { name: "💤│AFK", type: 2, parent_id: vocal });
console.log("Salons créés");

await api("PATCH", `/guilds/${G}`, {
  system_channel_id: salons.arrivees,
  system_channel_flags: 0b1010, // pas de messages de boost ni de conseils
  afk_channel_id: salons.afk,
  afk_timeout: 900,
});

// 4. Questionnaire d'accueil -------------------------------------------------
const option = (title, emoji_name, role_ids = [], channel_ids = [], description) => ({
  id: nouvelId(), title, emoji_name, role_ids, channel_ids,
  ...(description ? { description } : {}),
});
await api("PUT", `/guilds/${G}/onboarding`, {
  enabled: true,
  mode: 0,
  default_channel_ids: [
    salons.regles, salons.annonces, salons.nouveautes, salons.guides, salons.arrivees,
    salons.general, salons.presentations, salons.captures, salons["hors-sujet"],
    salons.linux, salons.setups, salons.applications, salons.idees,
    salons.aide, salons.bugs, salons.vocal, salons["vocal-aide"],
  ],
  prompts: [
    {
      id: nouvelId(), type: 0, title: "Quelle langue parles-tu ? / Which language do you speak?",
      single_select: false, required: true, in_onboarding: true,
      options: [
        option("Français", "🇫🇷", [roles.fr]),
        option("English", "🇬🇧", [roles.en], [salons.english]),
      ],
    },
    {
      id: nouvelId(), type: 0, title: "Qu'est-ce qui t'amène ici ?",
      single_select: false, required: true, in_onboarding: true,
      options: [
        option("Je découvre Linux", "🌱", [roles.debutant], [],
          "Pas de question bête : on t'aide pas à pas"),
        option("Jouer", "🎮", [roles.joueur],
          [salons.jeux, salons.grenlaunch, salons["cherche-joueurs"], salons["vocal-jeux"]],
          "Les jeux sous grenOS, GrenLaunch, le jeu en nuage"),
        option("Tester les versions bêta", "🧪", [roles.beta],
          [salons["beta-tests"], salons["retours-beta"]],
          "Essayer les images avant tout le monde"),
        option("Contribuer au code", "🛠️", [roles.dev],
          [salons.dev, salons["agents-ia"], salons.github],
          "Le développement de grenOS et ses agents IA"),
      ],
    },
    {
      id: nouvelId(), type: 0, title: "Quelle carte graphique as-tu ?",
      single_select: true, required: false, in_onboarding: true,
      options: [
        option("NVIDIA", "🟩", [roles.nvidia]),
        option("AMD", "🟥", [roles.amd]),
        option("Intel", "🟦", [roles.intel]),
      ],
    },
    {
      id: nouvelId(), type: 0, title: "Pour quoi veux-tu être notifié ?",
      single_select: false, required: false, in_onboarding: true,
      options: [
        option("Les annonces importantes", "📢", [roles.pingAnnonces]),
        option("Chaque nouveauté de grenOS", "✨", [roles.pingNouveautes]),
        option("Les nouvelles versions bêta", "🧪", [roles.pingBeta]),
      ],
    },
  ],
});
console.log("Questionnaire d'accueil en place");

// 5. AutoMod -----------------------------------------------------------------
const bloquer = [
  { type: 1, metadata: { custom_message: "Message bloqué par la modération automatique." } },
  { type: 2, metadata: { channel_id: salons.logs } },
];
await api("POST", `/guilds/${G}/auto-moderation/rules`, {
  name: "Spam", event_type: 1, trigger_type: 3, actions: bloquer, enabled: true,
});
await api("POST", `/guilds/${G}/auto-moderation/rules`, {
  name: "Mentions en masse", event_type: 1, trigger_type: 5,
  trigger_metadata: { mention_total_limit: 5, mention_raid_protection_enabled: true },
  actions: bloquer, enabled: true,
});
await api("POST", `/guilds/${G}/auto-moderation/rules`, {
  name: "Insultes et contenu sexuel", event_type: 1, trigger_type: 4,
  trigger_metadata: { presets: [1, 2, 3] },
  actions: bloquer, enabled: true,
});
await api("POST", `/guilds/${G}/auto-moderation/rules`, {
  name: "Liens d'arnaque", event_type: 1, trigger_type: 1,
  trigger_metadata: {
    keyword_filter: ["*discord-nitro*", "*free nitro*", "*nitro gratuit*", "*steamcommunlty*", "*discordgift*"],
  },
  actions: bloquer, enabled: true,
});
console.log("AutoMod en place");

// 6. Premiers messages ------------------------------------------------------
const VIOLET = 0x6d5ff0;
const mention = (cle) => `<#${salons[cle]}>`;
const regles = await api("POST", `/channels/${salons.regles}/messages`, {
  embeds: [
    {
      color: VIOLET,
      title: "📜 Les règles",
      description: [
        "1️⃣ **Respecte tout le monde.** Pas d'insultes, de harcèlement ni de discrimination.",
        "2️⃣ **Pas de spam ni de pub** sans l'accord de la modération.",
        `3️⃣ **Les demandes d'aide vont dans ${mention("aide")}**, un sujet par problème.`,
        "4️⃣ **Pas de contenu choquant, illégal ou piraté.**",
        "5️⃣ **Ne partage jamais de mot de passe, de jeton ou d'information personnelle**, ni les tiens ni ceux des autres.",
        "6️⃣ **Français ou anglais**, les deux sont bienvenus.",
        "",
        "La modération peut retirer un message ou exclure quelqu'un qui ne respecte pas ces règles.",
      ].join("\n"),
    },
    {
      color: VIOLET,
      title: "📜 Rules",
      description: [
        "1️⃣ **Respect everyone.** No insults, harassment or discrimination.",
        "2️⃣ **No spam or ads** without the moderators' approval.",
        `3️⃣ **Help requests go to ${mention("aide")}**, one post per problem.`,
        "4️⃣ **No shocking, illegal or pirated content.**",
        "5️⃣ **Never share passwords, tokens or personal information.**",
        "6️⃣ **French or English**, both are welcome.",
      ].join("\n"),
    },
    {
      color: VIOLET,
      title: "🧭 Par où commencer ?",
      description: [
        `• ${mention("guides")} : installer grenOS et bien démarrer`,
        `• ${mention("presentations")} : présente-toi`,
        `• ${mention("aide")} : un souci ? ouvre un sujet`,
        `• ${mention("idees")} : propose ce qui manque à grenOS`,
        "",
        "Tes rôles et salons se changent à tout moment dans **Salons et rôles**, en haut de la liste des salons.",
      ].join("\n"),
    },
  ],
});
await api("PUT", `/channels/${salons.regles}/pins/${regles.id}`);

const annonce = await api("POST", `/channels/${salons.annonces}/messages`, {
  embeds: [
    {
      color: VIOLET,
      title: "Bienvenue sur le Discord de grenOS !",
      url: "https://grenos.vercel.app",
      description: [
        "grenOS est un système Linux gratuit, basé sur Debian : un bureau écrit pour lui, un magasin d'applications en un clic, et tous tes jeux au même endroit.",
        "",
        "• **Télécharger** : https://grenos.vercel.app/download",
        "• **Code source** : https://github.com/Grenofar/grenOS",
        "• **Reddit** : https://www.reddit.com/r/grenOS",
        "",
        "Tape **/telecharger**, **/nouveautes**, **/aide** ou **/grenos** dans n'importe quel salon.",
      ].join("\n"),
    },
  ],
});
await api("PUT", `/channels/${salons.annonces}/pins/${annonce.id}`);

// Les guides : un sujet par guide dans le forum
const tags = (await api("GET", `/channels/${salons.guides}`)).available_tags;
const tag = (nom) => tags.find((t) => t.name === nom)?.id;
const guides = [
  {
    name: "💿 Installer grenOS", tag: "Installation",
    texte: [
      "1️⃣ **Télécharge l'ISO** sur https://grenos.vercel.app/download",
      "2️⃣ **Prépare une clé USB** (8 Go ou plus) avec **Ventoy** ou **balenaEtcher**.",
      "3️⃣ **Démarre sur la clé** : au démarrage du PC, appuie sur F12, F2, F8 ou Échap (selon la marque) et choisis la clé.",
      "4️⃣ **Essaie grenOS sans rien installer**, puis lance l'installation depuis le bureau si tout te plaît.",
      "",
      `Bloqué à une étape ? Ouvre un sujet dans ${mention("aide")} avec l'étiquette Installation.`,
    ],
  },
  {
    name: "🌱 Premiers pas sur grenOS", tag: "Premiers pas",
    texte: [
      "• **Installer une application** : ouvre le magasin d'applications, un clic suffit.",
      "• **Mises à jour** : grenOS les vérifie au démarrage ; le bouton de la barre indique combien il y en a.",
      "• **GrenShell**, le terminal : il te propose la suite de tes commandes pendant que tu tapes.",
      "• **Carte NVIDIA** : « Préparer le matériel » installe le bon pilote.",
      "",
      "Tape **/nouveautes** pour voir ce qui vient de changer.",
    ],
  },
  {
    name: "🎮 Jouer sur grenOS", tag: "Jeux",
    texte: [
      "• **GrenLaunch** rassemble tous tes jeux : Steam, Heroic (Epic, GOG) et le jeu en nuage.",
      "• **Jeux avec anti-triche** (Valorant, Fortnite, Rainbow Six…) : ils ne tournent pas sous Linux, mais GrenLaunch propose « Jouer en nuage » quand c'est possible.",
      "• Pour savoir si un jeu Steam marche sous Linux : https://www.protondb.com",
      "",
      `Choisis « Jouer » dans **Salons et rôles** pour voir les salons de jeux.`,
    ],
  },
];
for (const g of guides) {
  await api("POST", `/channels/${salons.guides}/threads`, {
    name: g.name,
    applied_tags: [tag(g.tag)].filter(Boolean),
    message: { embeds: [{ color: VIOLET, title: g.name, description: g.texte.join("\n") }] },
  });
}
console.log("Règles, annonce et guides publiés");

// 7. Commandes du bot ---------------------------------------------------------
await api("PUT", `/applications/${app.id}/guilds/${G}/commands`, [
  { name: "telecharger", description: "Où et comment télécharger grenOS" },
  {
    name: "nouveautes", description: "Les dernières nouveautés de grenOS",
    options: [{
      type: 4, name: "nombre", description: "Combien (1 à 5)",
      required: false, min_value: 1, max_value: 5,
    }],
  },
  { name: "aide", description: "Comment demander de l'aide" },
  { name: "grenos", description: "C'est quoi grenOS ? Les liens utiles" },
]);
console.log("Commandes du bot déclarées");
console.log("\nTerminé.");
