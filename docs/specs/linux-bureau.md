# Le bureau de grenOS

> Réécrit par Claude le 2026-09-23, **en remplacement d'une version d'agent
> presque entièrement inventée** (barre en haut, programmes « en TypeScript »,
> compte renommé d'office en `grenofar`, catalogue servi par le dépôt APT :
> rien de tout cela n'existait). Chaque fait ci-dessous a été relu dans le
> fichier qu'il décrit. Si tu modifies le code, corrige cette page — un
> document faux est pire que pas de document, parce que les agents le lisent
> comme une source.

## 1. Ce qui démarre, dans l'ordre

```
lightdm  →  /usr/share/xsessions/grenos.desktop  →  /usr/bin/grenos-session
                                                        ├── grenos-bureau   (le fond et les icônes)
                                                        ├── grenos-shell    (la barre et le menu)
                                                        └── exec openbox    (les fenêtres)
```

`grenos-session` (un script shell) fait, dans cet ordre : les variables
d'environnement, la langue lue dans `/etc/default/locale`, l'écran qui ne
s'éteint pas, la définition d'écran retenue, la présence ou non de
l'installateur selon qu'on est sur une vraie machine, les services discrets
(presse-papiers des machines virtuelles, agent d'autorisations), le bureau, la
preuve de session, la barre, et l'accueil au premier lancement. Il finit par
`exec openbox` : **c'est openbox qui tient la session**, et quand il s'arrête,
la session se ferme.

`grenos-bureau` et `grenos-shell` sont lancés par `grenos-veilleur`, qui les
relance s'ils tombent — un bureau sans barre est un bureau perdu.

**Rien n'est composé par la carte graphique.** C'est le choix fondateur : Plasma
a été retiré le 18 septembre 2026 parce qu'il tombait à trois images par
seconde dans une machine virtuelle sans accélération 3D.

## 2. Les programmes

Tous sont écrits en **Python 3 avec GTK 3**, dans `linux/config/includes.chroot/usr/bin/`.

| Programme | Ce qu'il fait |
|---|---|
| `grenos-shell` | La barre **en bas**, icônes au centre : bouton grenOS, épinglées, fenêtres ouvertes, heure. Le menu s'ouvre sur le bouton ou par Ctrl+Échap. Elle réserve sa bande par `_NET_WM_STRUT`, posé avec `xprop` (GTK ne l'écrit pas). |
| `grenos-bureau` | Le fond d'écran **et** les icônes du dossier `~/Bureau`. La même fenêtre peint le papier peint : personne ne se dispute la racine de l'écran. |
| `grenos-premier` | Le tout premier écran : il demande un nom. Voir §4. |
| `grenos-parametres` | Sept pages : apparence, écran, son, réseau, compte, mises à jour, matériel. |
| `grenos-taches` | Le gestionnaire de tâches : jauges processeur et mémoire, liste triable, fin de tâche. Tout est lu dans `/proc`. |
| `grenplace` | Le magasin. Voir §5. |
| `grenos-maj` | La mise à jour, dans une fenêtre à barre de progression — jamais un terminal. |
| `grenos-bienvenue` | L'accueil, au premier lancement puis dans le menu. |
| `grenos-arret` | Fermer la session, redémarrer, éteindre. |
| `grenos-theme` | Bascule jour/nuit (Meta+T), et prévient la barre par `SIGUSR1`. |
| `grenos-fond` | Pose le fond d'écran (utile hors session et pour l'écran de connexion). |
| `grenos-menu` | Ouvre le menu, ou le referme s'il est ouvert : envoie `SIGUSR2` à la barre. |
| `grenos-dire` | Dépose un billet que `grenos-preuve` relaie sur le port série. |
| `grenos-preuve` | Service root : relaie les billets, et annonce l'ouverture de session. |

Les modules partagés sont dans `/usr/lib/grenos/` : `grenosui.py` (**toute la
charte graphique et la seule palette**), `ecran.py` (RandR), `son.py`
(PipeWire par `pactl`), `materiel.py` (`/proc`, `lspci`), `verif-style.py`
(contrôle des feuilles de style à la construction).

## 3. Où vivent les choix de la personne

Dans `~/.config/grenos/` :

| Fichier | Contenu réel |
|---|---|
| `theme` | `jour` ou `nuit` — **pas** `light`/`dark` |
| `barre.json` | La liste des applications épinglées : `[{nom, commande, icone}]` |
| `bureau.json` | La position des icônes : `{"nom du fichier": [x, y]}` |
| `ecran` | Trois lignes : sortie, définition, fréquence (ce que `xrandr` doit réappliquer) |
| `fond` | Le chemin de l'image de fond choisie — **c'est ce fichier, pas `ecran`** |
| `accueil-vu` | Marque que l'accueil a déjà été montré |
| `installer-pose` | Marque que le raccourci d'installation a déjà été posé |

Et à l'échelle de la machine : `/etc/grenos/identite` (`login`, `nom`,
`machine`), écrit une seule fois par `grenos-premier`.

## 4. Le premier démarrage : le nom

`grenos-premier.service` s'exécute **avant lightdm**, une seule fois
(`ConditionPathExists=!/etc/grenos/identite`), sur son propre serveur X
(vt7, par `grenos-premier-x`).

Il **demande un nom à la personne** — il n'en impose aucun. « Léa Martin »
devient le compte `lea`, la maison `/home/lea`, et l'adresse `lea@grenos`,
affichée en direct pendant la frappe. Puis il renomme le compte d'uid 1000
(`usermod -l -d -m`, `groupmod -n`), écrit `/etc/grenos/identite`,
`/etc/lightdm/lightdm.conf` (l'ouverture automatique) et
`/etc/sudoers.d/grenos-identite`.

**Deux pièges déjà payés**, à ne pas réintroduire :

- LightDM lit `lightdm.conf` **après** `lightdm.conf.d/` : c'est donc lui qui
  décide, et live-config y écrit le compte du live. Écrire seulement dans
  `lightdm.conf.d/` laissait une machine où personne ne pouvait entrer.
- Si le renommage échoue, on **garde l'ancien nom** plutôt que d'ouvrir la
  session vers un compte qui n'existe pas.

## 5. GrenPlace et son catalogue

GrenPlace **ne connaît aucune application**. Au lancement il demande le
catalogue, publié par la CI depuis `main` dans la pré-version GitHub
`depot-apt`, à côté du dépôt des mises à jour (§ 6) :

```
https://github.com/Grenofar/grenOS/releases/download/depot-apt/magasin.json
```

`linux/tools/publier-catalogue.py` le vérifie (chaque paquet existe, aucune
application n'a disparu) et l'écrit ; `linux.yml` le dépose. Il vivait dans le
bucket Supabase `catalogue` jusqu'au 2 décembre 2026 (voir § 6). grenget, le
pont de l'interface et le site lisent la même adresse.

Trois sources, dans cet ordre : en ligne → la copie gardée dans
`~/.cache/grenos/catalogue.json` → celle livrée dans
`/usr/share/grenos/catalogue.json`.

La source du catalogue est `linux/data/catalogue.json`, publiée par
`linux/tools/publier-catalogue.py` (qui valide chaque fiche avant de déposer).
**Cela n'a aucun rapport avec le dépôt APT** : ce sont deux mécanismes
distincts.

Une fiche porte : `slug`, `nom`, `rayon`, `editeur`, `description`, `logo`
(une **adresse**, l'image n'est pas stockée chez nous), `source`
(`flatpak` ou `apt`), `identifiant`, `site`.

**La fiche dit quoi installer, jamais comment.** La commande est construite
par le client, et tout identifiant qui ne ressemble pas à un nom de paquet est
refusé (`^[A-Za-z0-9][A-Za-z0-9._+-]*$`). Sans cela, modifier le catalogue
reviendrait à faire exécuter n'importe quoi sur toutes les machines.

## 6. Les mises à jour

### Comment se fait une mise à jour, du dépôt jusqu'au PC

Une mise à jour de grenOS, ce sont **deux paquets Debian** que la CI fabrique
à partir de ce dépôt, qu'elle dépose dans le dépôt APT, et que chaque PC
installe à son redémarrage. Personne ne fabrique ni ne numérote un paquet à la
main.

**1. Ce qu'on écrit.** Tout ce qui finit sur la machine vit sous
`linux/config/includes.chroot/` (les programmes dans `usr/bin/` et
`usr/lib/grenos/`, les réglages dans `etc/`, les services dans
`etc/systemd/system/`…), et la liste des paquets Debian de grenOS dans
`linux/config/package-lists/grenos.list.chroot`. Chaque changement visible
ajoute une entrée **en tête** de
`linux/config/includes.chroot/usr/share/grenos/nouveautes.json`, écrite pour
la personne : c'est ce que la fenêtre Mises à jour et la notification lui
diront.

**2. Les deux paquets** (`linux/tools/make-deb.sh <version> <dossier>`, étape
« Le paquet grenOS » de `linux.yml`, sur toutes les branches) :

- **`grenos-desktop`** — les fichiers : tout `usr/bin/`, tout
  `usr/lib/grenos/`, les réglages `*grenos*.conf` de `/etc`, les services, le
  thème, les fonds d'écran, `nouveautes.json`, la clé publique du dépôt.
  Toujours par globs, jamais par liste : un fichier oublié dans une liste
  arrive avec l'ISO mais pas avec la mise à jour, et personne ne le voit.
  `make-deb.sh` refuse aussi un programme qui importe un module Python que ni
  Python ni le paquet ne fournissent. Son `postinst` lance
  `appliquer-systeme`, qui allume les services, pose les entrées de menu et
  les réglages de `/etc` : c'est ce qui permet à une mise à jour d'apporter un
  service neuf, et pas seulement des fichiers.
- **`grenos-systeme`** — aucun fichier : il **dépend** de tous les paquets de
  `grenos.list.chroot`, sauf ceux que l'installateur retire. Quand l'image
  gagne un paquet Debian, un PC déjà installé le reçoit en se mettant à jour.

`grenos-desktop` dépend de `grenos-systeme` de la même version. La version est
l'heure de la construction en UTC, `1.0.AAAAMMJJHHMM` (`1.0.202612030048`) :
chaque construction est plus récente que la précédente, il n'y a rien à
numéroter.

**3. Le dépôt.** `linux/tools/make-apt-repo.sh` fait l'index (`Packages`,
`Packages.gz`) et le `Release` qui porte leurs empreintes, le signe
(`InRelease`, `Release.gpg`) avec la clé du secret `APT_SIGNING_KEY`, et pose
à côté `nouveautes.json` et la clé publique. La même construction installe
aussi ces deux paquets dans l'image (le dossier `packages.chroot` de
live-build) : un PC fraîchement installé est exactement un PC à jour.

**4. Les essais, avant toute publication.** « La mise a jour fonctionne-t-elle »
part d'une Debian trixie nue, ajoute ce dépôt comme le fait l'image, et
installe (`linux/tools/essai-maj.sh`) ; sur `main`, il recommence avec le
dépôt publié, à son adresse GitHub. Plus loin, l'image démarre dans QEMU avec
une version plus récente servie par le runner, et la CI vérifie que la mise à
jour au démarrage l'installe vraiment.

**5. La publication : seulement `main`.** Une branche fabrique et essaie, elle
ne publie jamais (le 24 septembre, une branche d'agent avait écrasé le dépôt).
Quand une PR est fusionnée, la CI de `main` dépose les paquets **puis**
l'index dans `depot-apt` — une machine qui lit le nouvel index trouve déjà
ses paquets —, garde les trois dernières versions et retire les autres
(`linux/tools/apt-menage.py`).

**6. Sur le PC.**

- `grenos-maj-verif` (root, minuteur : quelques minutes après le démarrage,
  puis chaque jour) lit les dépôts, compte ce qui attend dans
  `/run/grenos/maj`, et compare le `nouveautes.json` en ligne à celui de la
  machine pour dire en phrases ce qu'apporte la mise à jour. Il n'installe
  rien ; il télécharge seulement, selon le mode choisi.
- Les dépôts sont lus par `grenos-lire-depots` (9 décembre), pour la
  vérification, la fenêtre et son repli : un dépôt d'un autre éditeur
  illisible (le vieux CUDA pour Debian 12, clé SHA-1) est nommé et laissé de
  côté. Seuls le dépôt de grenOS et ceux de Debian illisibles arrêtent la
  mise à jour.
- `grenos-maj-notifier`, dans la session, en fait une notification.
- La fenêtre **Mises à jour** (dans grenos-ui ; `grenos-maj` en repli) :
  « Mettre à jour et redémarrer » lance `grenos-maj-preparer` (root, par
  pkexec), qui télécharge, met à jour les applications Flatpak et **arme**
  l'installation au prochain démarrage. En mode « Automatiques »
  (`grenos-maj-reglage`), `grenos-maj-auto` prend le même chemin chaque jour.
- Au redémarrage, **avant le bureau**, `grenos-maj-demarrage` fait
  `apt-get full-upgrade` sur un écran plein aux couleurs de grenOS : les
  paquets grenOS, les correctifs Debian et les pilotes arrivent ensemble.
  Rien d'autre ne tourne — on ne remplace jamais le bureau pendant qu'il
  tourne (l'écran noir du 1er octobre). Le service se désarme ensuite ; si un
  pilote NVIDIA ou un noyau a changé, la machine redémarre une fois de plus
  (voir « Les pilotes » plus bas).

**En pratique, publier une mise à jour** : modifier les fichiers, ajouter
l'entrée de `nouveautes.json`, ouvrir une PR (la CI fabrique et essaie le
paquet, sans rien publier), la fusionner. Les PC la voient à leur
vérification suivante — au plus un jour — ou tout de suite par la fenêtre
Mises à jour.

### Le dépôt APT

Le dépôt APT de grenOS est un ensemble de fichiers statiques dans la
pré-version GitHub **`depot-apt`** du dépôt `Grenofar/grenOS` (le site, qui lit
les Releases pour proposer l'ISO, ignore les pré-versions). C'est un dépôt
**plat** — les fichiers d'une Release n'ont pas de dossiers — : à la racine,
les `.deb`, `Packages`, `Packages.gz`, `Release`, `InRelease`, `Release.gpg`,
`nouveautes.json` et la clé publique `grenos-apt.gpg`. La source s'écrit donc
avec `./` :

```
deb [signed-by=/usr/share/keyrings/grenos-apt.gpg] https://github.com/Grenofar/grenOS/releases/download/depot-apt ./
```

Il est signé par une clé OpenPGP gardée dans le secret GitHub
**`APT_SIGNING_KEY`**. Seule `main` publie (`linux.yml` › « Publier le depot
APT ») : les paquets d'abord, l'index ensuite, puis les trois dernières
versions restent et les plus vieilles partent (`linux/tools/apt-menage.py`).
Une seule exception : si la pré-version n'existe pas du tout, une branche la
crée — live-build fait un `apt update` avec la source de l'image en fin de
construction, et s'arrêterait sur un dépôt absent ; aucune machine ne le lit
encore à ce moment-là, et `main` le remplace à sa publication suivante.

L'image embarque la clé publique dans `/usr/share/keyrings/grenos-apt.gpg` et
la source dans `/etc/apt/sources.list.d/grenos.list`, avec
`signed-by=/usr/share/keyrings/grenos-apt.gpg` — **pas** dans
`trusted.gpg.d`, qui ferait confiance à cette clé pour tous les dépôts.

### Le passage de Supabase à GitHub

**Pourquoi GitHub (2 décembre 2026).** Le dépôt vivait dans le bucket public
Supabase `apt`, et sa clé dans le bucket privé `signing`. Chaque publication y
ajoutait ses paquets sans jamais retirer les anciens : 545 `.deb`, 2,3 Go pour
un stockage gratuit de 1 Go. Supabase a bloqué **tout** le stockage (HTTP 402,
`exceed_storage_size_quota`) : plus de clé pour la CI, plus de dépôt pour les
machines, plus aucune mise à jour pour personne. Une clé neuve a été faite
(l'ancienne est enfermée dans le bucket bloqué).

**Les machines installées avant le 2 décembre** lisent encore la source
Supabase et ne connaissent que l'ancienne clé : elles ne voient rien du dépôt
GitHub par elles-mêmes. Deux chemins les y font passer.

*La passerelle, automatique.* Le paquet grenOS emporte la nouvelle clé
publique (`/usr/share/grenos/grenos-apt.gpg`), et `appliquer-systeme` — lancé
à chaque installation du paquet — pose ensemble cette clé et la source GitHub
**si la machine lit encore Supabase** (une autre source ne bouge pas).
`.github/workflows/passerelle-supabase.yml` essaie toutes les heures : tant
que Supabase répond 402 il ne fait rien ; dès qu'il répond, il prend les
derniers paquets publiés sur GitHub, en fait un dépôt à l'ancienne forme signé
par l'**ancienne** clé (lue dans le bucket `signing`), **vide le bucket `apt`**
de ses vieux paquets, dépose ce dépôt-là, puis pose `passerelle.json` et ne
revient plus (`linux/tools/passerelle-supabase.py`). Une machine qui se met à
jour reçoit cette version, qui la fait passer sur GitHub ; les suivantes
viennent de GitHub. `--a-blanc` (case « a_blanc » du lancement à la main) dit
ce qui serait fait sans rien toucher.

*La commande, tout de suite.* Sans attendre Supabase, une seule commande fait
passer une machine. Elle vérifie l'empreinte de la clé avant de la poser : si
GitHub servait autre chose, rien ne change.

```
sudo sh -c 'set -e; f=$(mktemp); curl -fsSL https://github.com/Grenofar/grenOS/releases/download/depot-apt/grenos-apt.gpg -o "$f"; gpg --show-keys --with-colons "$f" 2>/dev/null | grep -q 8787C78E300B1EEBE04DA2D481021E48CC85CAC5 || { echo "Cle inattendue : rien n a ete change."; exit 1; }; install -m 0644 "$f" /usr/share/keyrings/grenos-apt.gpg; echo "deb [signed-by=/usr/share/keyrings/grenos-apt.gpg] https://github.com/Grenofar/grenOS/releases/download/depot-apt ./" > /etc/apt/sources.list.d/grenos.list; apt-get update'
```

Le PC principal de Grenofar est passé par cette commande le 2 décembre.
Pour les autres, la passerelle les fera passer seuls dès que Supabase
répondra ; d'ici là, ils restent sur leur version. La commande est aussi en
ligne, avec ses explications en anglais et en français, sur
grenos.vercel.app/tempcorr, que la page grenos.vercel.app/actualite présente
tant que dure le blocage.

**Le 3 décembre, mesuré.** La restriction ne touche pas que le stockage :
avec la vraie clé publique, la base répond 402 elle aussi (une fausse clé
reçoit 401 et laisse croire le contraire). Tout ce qui passe par Supabase
est donc muet : le formulaire de contact du site (mis en maintenance), le
compteur de téléchargements, et la passerelle. Le tableau de bord lui-même
ne liste plus les buckets. La période de facturation de l'organisation va du
30 au 30, et la restriction s'était remise dès le 30 novembre : attendre le
30 décembre ne garantit rien. Grenofar a effacé en SQL les fiches des 545
`.deb` (`set local storage.allow_delete_query = 'true'`) : `storage.objects`
ne compte plus que 8 fichiers (16 ko) dans `apt`, mais d'après Supabase les
fichiers eux-mêmes restent stockés, orphelins. Si le 402 dure, seul le
support de Supabase (ou l'offre Pro) peut les retirer. La passerelle n'a
alors plus rien à effacer : elle dépose seulement.

La clé privée du bucket `signing` ne doit pas être supprimée avant la
passerelle : c'est la seule que ces machines acceptent.

Les essais : `essai-depot-apt.sh` (les deux formes du dépôt lues par apt, et
une signature étrangère refusée, 8 cas), `passerelle-supabase.py --essai`
(7 cas), et `essai-maj.sh`, qui remet une machine dans l'état d'avant
(source Supabase, ancienne clé) et vérifie que le paquet la fait passer.

### Les pilotes

**Les pilotes** (3 décembre 2026) arrivent par la même mise à jour : le pilote
NVIDIA signé et le noyau d'Ubuntu (épinglés dans
`/etc/apt/preferences.d/nvidia-driver-580-open.pref`), le noyau, les firmwares
et Mesa de trixie-backports (`grenos-noyau.pref`), le microcode. Ils ne
servent qu'au démarrage suivant : `grenos-maj-demarrage` note les noyaux avant
d'installer, puis `grenos-pilotes-a-charger` dit si le module NVIDIA chargé
n'est plus celui des bibliothèques ou si un noyau a changé — et la machine
redémarre une fois de plus avant d'ouvrir le bureau. L'extension Flatpak du
pilote suit au démarrage d'après (`grenos-flatpak-nvidia`). Les micrologiciels
des appareils (fwupd) restent dans Réglages › Composants : un BIOS ne se met
pas à jour sans qu'on le demande.

## 7. Ce que la CI prouve, et ce qu'elle ne prouve pas

`.github/workflows/linux.yml` construit l'image, la démarre dans QEMU **avec
les deux disques qu'on livre** — celui de persistance et un disque vierge —,
tape un nom au premier écran, **clique** sur le bouton grenOS, ouvre le menu,
le gestionnaire de tâches, GrenPlace, les Jeux, le son et les Réglages, puis
la redémarre une seconde fois sous un firmware UEFI.

Ce qui est **exigé** : sans l'une de ces lignes, rien n'est publié.

```
grenos: premier ecran affiche, il demande un nom
grenos: nom choisi, la machine est a <nom>@grenos
grenos: session de bureau ouverte
grenos: barre prete, N epinglees
grenos: menu ouvert, N applications
grenos: taches ouvert, N processus
grenos: grenplace ouvert, N applications (<origine>)
grenos: maj: depot grenOS configure dans <fichier>
grenos: maj: trousseau du depot present
grenos: maj: grenos-desktop <version> est installe
grenos: disques : <liste>          (et « aucun » est refusé)
souris: le clic sur grenOS a ouvert le menu
```

Ce qui est **rapporté sans bloquer**, en attendant d'avoir été vu vert
plusieurs fois : la persistance, le clavier réellement en place, l'ouverture
du son, des Jeux et des Réglages, et le démarrage UEFI.

Sont aussi vérifiés, ailleurs dans le même flux :

- **la mise à jour**, dans un conteneur Debian nu : le dépôt est lu, le paquet
  installé avec ses dépendances, puis **une version plus récente en remplace
  une autre** en apportant un service et une entrée de menu qui n'existaient
  pas — et un réglage partagé effacé exprès revient, ce qui prouve que
  `appliquer-systeme` s'est exécuté ;
- **l'installateur** : les trente-quatre modules de la suite Calamares sont
  présents, l'habillage est le nôtre, le partitionnement propose tout le
  disque et laisse le choix manuel ;
- **le catalogue** : chaque paquet apt existe dans trixie, chaque adresse de
  logo répond, aucun rayon n'est mal écrit, et **aucune fiche n'a disparu** ;
- **l'image** : elle porte une partition EFI, donc elle démarre sur un PC
  récent, et la machine VirtualBox contient bien ses trois fichiers ;
- **nos programmes** : les dix modules et les douze programmes sont lus
  pendant la construction, et l'image importe Gtk, Gdk, Wnck et cairo.

Ce qu'elle ne prouve **toujours pas**, et il faut le dire : entendre le son
sur une vraie carte, une installation Calamares menée jusqu'au redémarrage sur
le disque, et une mise à jour lancée depuis une machine installée. Ces trois-là
demandent du matériel.
