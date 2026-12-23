# grenOS Serveur et GrenServeurs

La troisième famille de grenOS, à côté du bureau et de la Console. Elle a ses
paquets, son dépôt APT, sa version et sa CI : une mise à jour du serveur ne
touche ni grenOS ni la Console, et l'inverse non plus.

| | |
|---|---|
| **grenOS Serveur** | un système sans interface, pour les serveurs. Un terminal, `gren` et `grenget`. Environ 70 Mo de mémoire au repos. ISO (BIOS et UEFI, Secure Boot) ou image Docker. |
| **GrenServeurs** | une seule application, sous grenOS (GrenPlace) et sous Windows. À l'ouverture on choisit : gérer des serveurs, ou être un serveur. |

## Relier un serveur

Sur le serveur : `gren relier`. Il affiche un code de huit signes, valable dix
minutes et une seule fois. On le recopie dans GrenServeurs. C'est tout.

- **Même réseau** : le serveur est trouvé tout seul.
- **Derrière la box, dans un mesh, dans un autre mesh** : aussi. Le PC regarde
  le réseau au-dessus du sien, et un serveur dans un mesh demande à ce mesh un
  passage (UPnP), renouvelé toutes les demi-heures. Jamais à un routeur qui a
  une adresse publique : rien ne s'ouvre vers Internet. `grenserveur reseaux` dit
  ce qu'un PC voit.
- **Docker** : `docker load -i grenos-serveur-docker.tar.gz`, puis
  `docker run -d -p 2222:22 -p 47812:47812 -e GRENOS_PORT_SSH=2222 grenos-serveur`.
  Le code est dans `docker logs`. Garder `/etc/grenos-serveur` et `/srv/stockage`
  dans des volumes. `-e GRENOS_CLE='ssh-ed25519 …'` autorise un PC sans code.
- **Serveur loué** : « Serveur loué ? » dans la fenêtre d'ajout, ou
  `grenserveur autoriser 'ssh-ed25519 …'` sur le serveur.

En terminal, sur le PC qui gère : `grenserveur aide`.

## Une IA aux commandes

`grenserveur mcp` parle MCP : une IA voit et commande tous les serveurs reliés à
ce PC, par les mêmes connexions que la fenêtre. La page « IA » branche Claude en
un clic, ou donne le JSON (`grenserveur mcp json`) :

```json
{ "mcpServers": { "grenserveurs": { "command": "grenserveur", "args": ["mcp"] } } }
```

On y choisit « Tout faire », « Regarder seulement » ou « Couper », relu à chaque
demande, et on y lit tout ce qu'elle a fait.

## Comment ça marche

Rien ne tourne sur le serveur pour être géré. systemd écoute le port SSH ;
quand le PC se connecte, il lance un `dropbear` pour cette connexion, qui lance
`grenserveur api` (une ligne JSON par message). Le PC parti, il ne reste rien.
GrenServeurs raccroche quand sa fenêtre est cachée depuis une minute.

- Des clés, jamais de mot de passe. La clé du serveur est fabriquée chez lui,
  au premier besoin, et vérifiée à chaque connexion.
- Le code ne voyage pas : chaque côté prouve qu'il le connaît (HMAC-SHA256 sur
  une clé tirée du code par scrypt), et en même temps que les clés échangées
  sont les bonnes. Après cent mauvais codes, il faut en demander un autre.
- Un PC relié est administrateur du serveur.

| Port | |
|---|---|
| 22 | SSH, sur grenOS Serveur et sous Windows |
| 47822 | SSH, sur un grenOS ordinaire devenu serveur |
| 47812 | l'appairage, ouvert seulement pendant qu'un code est affiché |

## Où est quoi

| Dossier | |
|---|---|
| `outils/` | le programme `grenserveur` (Rust, Linux et Windows). `gren` et `grenget` sont le même, sous un autre nom. |
| `app/` | GrenServeurs (Tauri). Une fenêtre posée sur `outils/`. |
| `catalogue.json` | les applications proposées, toutes de Debian |
| `systeme/` | les services et réglages de l'OS |
| `paquet/` | les deux `.deb` et le dépôt APT |
| `image/` | l'ISO, son installateur, l'image Docker, et leurs essais |
| `windows/` | l'essai sur un vrai Windows |

## Publier une mise à jour

Changer `VERSION` (et la même version dans `outils/Cargo.toml`,
`app/Cargo.toml`, `app/tauri.conf.json`), ajouter une entrée en tête de
`nouveautes.json`. `serveur.yml` construit, installe l'ISO dans une machine
virtuelle, essaie l'image dans Docker et l'application sous Windows, puis
publie sur `main` : `depot-serveur` (lu par apt et GrenPlace) et `serveur` (les
téléchargements du site).

## Ce qui ne marche pas encore

- Sous Windows, un serveur se commande et range des fichiers, mais ses
  applications et ses mises à jour se gèrent chez lui.
- L'installateur ne connaît pas le Wi-Fi : un serveur se branche par câble.
- Le `.exe` n'est pas signé : SmartScreen prévient à la première ouverture.
- amd64 seulement.
