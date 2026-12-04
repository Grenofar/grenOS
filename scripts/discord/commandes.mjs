#!/usr/bin/env node
// Les commandes slash du bot de grenOS, en un seul endroit.
//
// installer.mjs les déclare au montage du serveur ; ce script les redéclare
// seul, sans rien toucher d'autre, après l'ajout d'une commande :
//
//   node --env-file=.env.discord scripts/discord/commandes.mjs
//
// Chaque commande répond dans apps/web/app/api/discord/route.ts.
import { fileURLToPath } from "node:url";

export const COMMANDES = [
  { name: "telecharger", description: "Où et comment télécharger grenOS" },
  {
    name: "nouveautes", description: "Les dernières nouveautés de grenOS",
    options: [{
      type: 4, name: "nombre", description: "Combien (1 à 5)",
      required: false, min_value: 1, max_value: 5,
    }],
  },
  { name: "actualite", description: "Ce qui se passe en ce moment : problèmes, nouveautés, annonces" },
  { name: "aide", description: "Comment demander de l'aide" },
  { name: "grenos", description: "C'est quoi grenOS ? Les liens utiles" },
];

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const JETON = process.env.DISCORD_TOKEN;
  if (!JETON) {
    console.error("DISCORD_TOKEN manque : mets-le dans .env.discord");
    process.exit(1);
  }
  const api = async (methode, chemin, corps) => {
    const r = await fetch("https://discord.com/api/v10" + chemin, {
      method: methode,
      headers: { Authorization: `Bot ${JETON}`, "Content-Type": "application/json" },
      body: corps === undefined ? undefined : JSON.stringify(corps),
    });
    const json = await r.json().catch(() => null);
    if (!r.ok) throw new Error(`${methode} ${chemin} : ${r.status} ${JSON.stringify(json)}`);
    return json;
  };
  const app = await api("GET", "/applications/@me");
  const [serveur] = await api("GET", "/users/@me/guilds");
  const faites = await api("PUT", `/applications/${app.id}/guilds/${serveur.id}/commands`, COMMANDES);
  console.log("Commandes déclarées :", faites.map((c) => "/" + c.name).join(" "));
}
