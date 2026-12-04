# Le bot Discord de grenOS

Le serveur : https://discord.gg/jpjjDUQgMx — le Reddit : https://www.reddit.com/r/grenOS

Le bot fait deux choses :

1. **Il répond aux commandes slash** tapées sur le serveur.
2. **Il recopie l'actualité du site** (https://grenos.vercel.app/actualite)
   dans les salons #nouveautés et #annonces.

Rien ne tourne en continu : pas de connexion ouverte à garder, donc rien à
relancer, rien à renouveler, rien à payer.

## Les commandes

| Commande | Ce qu'elle répond |
| --- | --- |
| `/telecharger` | Où trouver l'ISO et comment faire la clé USB |
| `/nouveautes [nombre]` | Les 1 à 5 dernières entrées de `nouveautes.json` (celles que grenOS affiche) |
| `/actualite` | Les sujets de la page /actualite : problèmes, nouveautés, annonces |
| `/aide` | Comment demander de l'aide dans le forum #aide |
| `/grenos` | Ce qu'est grenOS, et les liens utiles |

Discord appelle `https://grenos-dev.vercel.app/api/discord` à chaque commande
(l'« Interactions Endpoint URL » de l'application). La réponse est écrite dans
[`apps/web/app/api/discord/route.ts`](../apps/web/app/api/discord/route.ts),
qui vérifie d'abord la signature Ed25519 de Discord.

La liste des commandes vit dans
[`scripts/discord/commandes.mjs`](../scripts/discord/commandes.mjs).

### Ajouter une commande

1. L'ajouter à `COMMANDES` dans `scripts/discord/commandes.mjs`.
2. Écrire sa réponse dans le `switch` de `route.ts`, puis pousser sur `main`
   (Vercel redéploie).
3. La déclarer auprès de Discord :

   ```bash
   node --env-file=.env.discord scripts/discord/commandes.mjs
   ```

## L'actualité du site, recopiée sur Discord

La page /actualite est faite de **sujets**, écrits dans
`lib/actualite.ts` du dépôt du site (`grenos-web-download`). Chaque sujet a un
`id` stable, un genre, une date, un titre et un texte en français et en
anglais. Le site les publie aussi en JSON : https://grenos.vercel.app/actualite.json.

[`scripts/discord/actualite.mjs`](../scripts/discord/actualite.mjs) lit ce
JSON et poste chaque sujet absent de Discord :

| Genre | Salon | Mention | Couleur |
| --- | --- | --- | --- |
| `nouveau` | ✨│nouveautés | 🔔 Nouveautés | vert |
| `annonce` | 📢│annonces | 🔔 Annonces | bleu |
| `probleme` | 📢│annonces | 🔔 Annonces | rouge |

Le script ne garde aucun état. Chaque message qu'il poste porte
`actualite:<id>` en pied ; à chaque passage il relit les 100 derniers messages
du bot dans ces salons et ne poste que les `id` qu'il n'y trouve pas. Le
relancer ne double donc rien. **Ne change jamais l'`id` d'un sujet déjà
publié** : il repartirait une seconde fois.

Deux tâches GitHub le lancent :

- **dans le dépôt du site**, `.github/workflows/discord-actualite.yml`, à
  chaque push qui touche `lib/actualite.ts` : le sujet part sur Discord tout de
  suite. Elle tire le JSON du fichier lui-même, sans attendre Vercel ;
- **ici**, [`discord-actualite.yml`](../.github/workflows/discord-actualite.yml),
  toutes les 30 minutes (à :07 et :37), le filet si la première a raté.

Chacune a besoin du secret `DISCORD_TOKEN` dans son dépôt ; sans lui, elle
reste verte avec un avertissement et ne poste rien.

### Publier une actualité

1. Ajouter un sujet en tête de son genre dans `lib/actualite.ts` du site, avec
   un `id` neuf (`AAAA-MM-JJ-quelques-mots`).
2. Pousser le site. Le sujet est sur Discord dans la minute.

Pour ne pas attendre : onglet **Actions** › **discord-actualite** ›
**Run workflow** (case « essai » pour voir sans poster), ou en local :

```bash
node --env-file=.env.discord scripts/discord/actualite.mjs --essai
```

Options : `--essai` montre sans poster, `--sans-mention` poste sans notifier
les rôles.

Un problème réglé quitte la page, mais son message reste sur Discord. Une
mise à jour qui le dit (« réglé ») est un nouveau sujet, avec son propre `id`.

## Monter le serveur

[`scripts/discord/installer.mjs`](../scripts/discord/installer.mjs) monte un
serveur neuf d'un coup : rôles, salons, forums, mode Communauté, questionnaire
d'accueil, AutoMod, règles, logo et commandes. **Il efface les salons et rôles
existants** : il refuse de tourner sur un serveur de plus de deux membres.

```bash
node --env-file=.env.discord scripts/discord/installer.mjs
```

## Le jeton

`.env.discord`, à la racine, ignoré par Git, contient une seule ligne :

```
DISCORD_TOKEN=...
```

Le même jeton va dans le secret GitHub `DISCORD_TOKEN` des deux dépôts,
grenOS et grenos-web-download (Settings › Secrets and variables › Actions),
pour les tâches d'actualité. Il ne doit
jamais apparaître dans un fichier suivi, un commit ou un journal : le dépôt
est public. S'il fuit, le régénérer dans le portail développeur de Discord
(Bot › Reset Token), puis remplacer les deux copies.
