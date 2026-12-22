# grenOS Console — le mode jeu de grenOS

Une deuxième interface de grenOS, façon console de salon : la bibliothèque de
jeux en grandes tuiles, tout à la manette (et aussi au clavier et à la
souris), un clavier virtuel AZERTY avec les accents français, tes amis Steam, la
mise en veille, le réveil par la manette, et le bureau grenOS à un bouton.

**État : version 0.3.** `app/` est l'application (Rust, Tauri,
comme `linux/ui`) ; `web/` ses pages. Dans un simple navigateur
(`apercu.py`), les mêmes pages tournent en **maquette** : lancements,
installations, veille et désinstallation y sont simulés.

## Le principe : zéro impact si on ne l'installe pas

- grenOS de base ne contient **rien** de la Console, sauf la carte « Mode
  jeu » de Paramètres (`linux/ui/src/mode_jeu.rs` et la page « Mode jeu » de `reglages.js`) :
  un bouton, et le code qui va chercher le paquet ; et, dans
  `grenos-session`, la ligne qui ouvre la Console au démarrage **si** elle
  est installée **et** que la personne l'a choisi.
- Rien de ce dossier n'entre dans `linux/config/includes.chroot`, dans le
  paquet `grenos-desktop` ou dans l'ISO.
- Tant qu'on ne clique pas « Installer » : aucun paquet, aucun fichier, aucun
  service, aucune règle udev, rien au démarrage, aucun appel réseau.
- Le paquet est stocké **uniquement sur GitHub** : un fichier
  `grenos-console_<version>_amd64.deb` et son `SHA256SUMS`, attachés à une
  version publiée du dépôt `Grenofar/grenOS` (étiquette `console-v<version>`).
  Rien n'est hébergé ailleurs (ni Supabase, ni Vercel).
- **Désinstaller** (dans Paramètres, et aussi dans les Réglages de la Console)
  remet le PC exactement comme avant.

## Installer, désinstaller : ce qui se passe

| Étape | Ce qui arrive sur le PC |
|---|---|
| grenOS installé, Console pas installée | rien |
| Paramètres → « Installer grenOS Console » | téléchargement depuis `github.com/Grenofar/grenOS/releases/download/…` dans `~/.cache/grenos/console/`, somme SHA-256 vérifiée, `apt-get install ./…deb`, puis le `.deb` téléchargé est effacé |
| Paquet installé | les fichiers de la liste ci-dessous ; la règle de réveil s'applique à la manette déjà branchée. **Aucun service, aucun démarrage automatique** : la Console ne tourne que quand on l'ouvre (menu, ou au démarrage si on l'a choisi) |
| Réglages → Démarrage → « grenOS Console » | `~/.config/grenos/demarrage` contient `console` ; `grenos-session` ouvre la Console au démarrage, le bureau reste dessous |
| Réglages → couper « Réveil par la manette » | `/etc/grenos-console/reveil-coupe`, et les ports USB reprennent leur réglage d'avant |
| Paramètres → « Désinstaller » | `apt-get purge grenos-console` : les ports USB reprennent leur réglage d'avant (prerm), dpkg retire les fichiers, le postrm efface `/run/grenos-console` et `/etc/grenos-console` ; puis `~/.local/share/fr.grenos.console`, `~/.cache/fr.grenos.console`, `~/.cache/grenos/console`, `~/.config/grenos-console` (la clé Steam) et `~/.config/grenos/demarrage` sont effacés |

Les fichiers du paquet (`paquet/construire.sh`) :

```
/usr/bin/grenos-console                               l'application (pages intégrées)
/usr/share/applications/grenos-console.desktop        son entrée dans le menu
/usr/share/icons/hicolor/512x512/apps/grenos-console.png
/usr/lib/grenos-console/reveil-parents                appelé par la règle udev
/usr/lib/grenos-console/grenos-console-reveil         le réglage, par pkexec
/usr/lib/udev/rules.d/90-grenos-console-reveil.rules
/usr/share/polkit-1/actions/fr.grenos.console.policy
/usr/share/doc/grenos-console/README.md
```

## Jeu en cours, bouton Xbox, bureau

- Un jeu lancé depuis la Console la cache : le jeu a l'écran. Le **bouton
  Xbox** la fait revenir, **sans fermer le jeu** (`app/src/manette.rs` lit
  le bouton dans `/dev/input`, même quand le jeu a le focus).
- Lancer un autre jeu alors qu'un jeu est ouvert : la Console **demande**
  (« Fermer X et lancer Y », « Revenir à X », « Annuler »). Fermer : le
  groupe de processus du jeu Steam, les processus du jeu Epic ou Heroic
  (reconnus à son dossier), ou `flatpak kill`.
- Un jeu quitté depuis son propre menu : la Console revient d'elle-même.
- « Bureau grenOS » (une tuile de l'accueil, le menu ☰, les Réglages) : la
  Console se cache, le bureau et ses applications sont dessous ; le bouton
  Xbox ou « grenOS Console » dans le menu la rappellent.
- Une seule Console à la fois (prise Unix dans `$XDG_RUNTIME_DIR`).

## Les applications, par-dessus le jeu

Spotify, YouTube, Discord, Twitch, Netflix, Prime Video, Deezer et le
navigateur s'ouvrent sans fermer le jeu (`app/src/applis.rs`). Installée, c'est
l'application ; sinon, son site dans le navigateur choisi. YouTube ouvre son
interface de télé, dans la fenêtre de la Console.

- **Le navigateur** : ceux du PC (paquet Debian ou Flatpak), ceux de Flathub
  à installer d'un bouton, ou celui de la Console (WebKit). Les films
  protégés (Netflix, Prime Video, Spotify sur le web) demandent un vrai
  navigateur : la Console le dit au lieu d'ouvrir une page qui ne lit rien.
- **La souris** (`app/src/pointeur.rs`) : stick gauche, A clique (tenu : on
  glisse), X clic droit, stick droit défile, B page précédente, LB / RB
  onglets, croix les flèches, ☰ Entrée. Le rond est une fenêtre GTK que la
  souris traverse ; XFixes dit la forme de la flèche (main, barre de texte),
  avec les images du thème pour les applications qui ne la nomment pas. Une
  vraie souris bouge : la flèche habituelle revient.
- **Le petit clavier** (`web/petit-clavier.*`) : il s'ouvre sur un clic dans
  un champ de texte, ou avec Y. Il ne prend jamais le focus ; chaque lettre
  est tapée par XTest à sa vraie place sur le clavier de la personne.
- **Discord** : ouvert, en vocal (il écoute le micro), micro coupé ou non —
  lu dans `pactl`, sans compte ni jeton.
- **Steam Big Picture** : ses écrans par les liens `steam://` (Big Picture,
  téléchargements, amis, page d'un jeu, boutique).

## Affichage et confort

Taille du texte et des tuiles, contraste élevé, couleur du cadre, animations,
vibrations, vitesse de la souris. Les textes secondaires tiennent un contraste
d'au moins 6:1.

## Les amis

Steam : le compte connecté sur ce PC, et la clé Web API de la personne
(Réglages → Amis, une fois ; gardée en 0600 dans
`~/.config/grenos-console/steam-cle`). La Console demande à Steam, et à lui
seul, la liste d'amis et leur présence (en jeu, en ligne, absent). Epic : la
présence passe par un autre protocole, à venir ; la Console dit seulement si
un compte Epic est connecté.

## Les mises à jour : seulement pour la Console

La Console a ses **propres paquets de mise à jour**, à part de ceux de grenOS :

- `linux.yml` ignore `linux/console/**` : changer la Console ne reconstruit
  pas grenOS, ne publie pas d'image et ne met rien dans le dépôt APT de
  grenOS. Une mise à jour de grenOS ne touche donc jamais la Console, et
  inversement.
- `.github/workflows/console.yml` construit `grenos-console` à chaque
  changement de `linux/console/` (sur une branche : vérifier et construire
  seulement). Sur `main`, il publie une version GitHub `console-v<version>`
  — jamais marquée « Latest » — **seulement si `VERSION` a changé**.
- Pour sortir une mise à jour de la Console : changer `VERSION`, et ajouter
  en tête de `nouveautes.json` (celui de ce dossier, pas celui de grenOS)
  une entrée avec cette version. Le workflow refuse sinon.
- Sur le PC, la Console (Réglages → « Chercher une mise à jour ») ou
  Paramètres demandent la dernière version `console-v…` à GitHub, seulement
  quand on clique, puis installent ce seul paquet. Pas de vérification en
  arrière-plan.

## L'alimentation

- PC éteint : il s'allume au bouton, comme un PC ordinaire. Jamais à la
  manette depuis l'arrêt complet.
- Menu (☰) → « Mettre en veille » : `systemctl suspend`.
- En veille, une touche de la manette réveille le PC. La règle udev
  `systeme/90-grenos-console-reveil.rules` reconnaît les manettes Xbox et
  PlayStation en câble USB et l'adaptateur sans fil Xbox ; `reveil-parents`
  écrit `enabled` dans `power/wakeup` de la manette et de chaque concentrateur
  jusqu'au contrôleur USB, en notant la valeur d'avant dans
  `/run/grenos-console/reveil-avant`. Le BIOS doit laisser l'USB alimenté en
  veille (« ErP » désactivé). En Bluetooth, la manette ne peut pas réveiller
  le PC.
- À vérifier sur un vrai PC avant la première version publiée :
  `power/wakeup` existe pour la manette, et un appui sort de la veille.

## Les gestes

| Manette | Clavier | Ce que ça fait |
|---|---|---|
| croix, stick gauche | flèches | se déplacer (une direction tenue se répète) |
| A | Entrée | choisir, jouer |
| B | Échap, Retour arrière | revenir |
| X | Tab | détails du jeu |
| Y | Espace | rechercher (clavier virtuel) |
| LB / RB | Q / E, Page préc. / suiv. | onglet précédent / suivant |
| Vue (⧉) | V | amis |
| Menu (☰) | F1 | menu rapide : jeu en cours, amis, recherche, bureau, veille, éteindre |
| Xbox | Début | revenir à la Console (depuis un jeu ou le bureau), ou au jeu ouvert |

Le clavier virtuel : A tape, X efface, Y espace, LB majuscule (deux fois :
verrouillée), RB accents et ponctuation (é è ê ë à â ç ù œ æ « » …),
Menu valide, B ferme. Au vrai clavier, on tape directement.

## Le code

- `web/pont.js` — les **mêmes commandes** que GrenLaunch (`lance_vue`,
  `lance_jouer`, `lance_installer`, `lance_steam_installer`, `lance_ouvrir`,
  et `installer` pour le lanceur Epic), mêmes arguments et mêmes événements.
  Dans un navigateur, elles sont simulées et disent le vrai geste
  (`steam://rungameid/…`, `heroic://launch?…`, `com.epicgames.launcher://…`,
  `flatpak run …`), calculé comme `linux/ui/src/lance.rs`.
- `web/manette.js` — l'API Gamepad (disposition standard, Xbox), le clavier,
  la souris, et la navigation « spatiale » au focus.
- `web/clavier.js` — le clavier virtuel.
- `web/reveil.js` — le réglage « Réveil par la manette ».
- `web/console.js` — les écrans : Accueil, Bibliothèque (catégories),
  Boutique (vitrine et rayons), Réglages, fiches, recherche, amis, menu
  rapide, guide de départ.
- `app/` — l'application : `lance.rs` et `steam_compte.rs` de `linux/ui`
  inclus tels quels, `console.rs` (version, mise à jour, désinstaller,
  réveil, veille, bureau, démarrage, jeu ouvert), `manette.rs` (le bouton
  Xbox), `amis.rs` (Steam).
- `systeme/` — la règle udev, ses deux assistants et l'action polkit.
- `paquet/` — `control`, `postinst`, `prerm`, `postrm`, `construire.sh`.
- `parametres/carte-mode-jeu.js` — la carte de Paramètres, et le cahier des
  charges des commandes Rust `console_etat`, `console_installer`,
  `console_desinstaller`.

## Essayer la maquette

```bash
python3 linux/console/apercu.py 8771
```

Puis ouvrir http://127.0.0.1:8771 et appuyer sur une touche de la manette
(le navigateur ne la montre qu'après un premier appui, page au premier plan).
Le serveur ne fait que lire : `web/` et le catalogue `jeux.json` de
GrenLaunch.

## Essayer l'application sur un PC grenOS

```bash
sh linux/console/paquet/construire.sh 0.3.1 /tmp/console
sudo apt install /tmp/console/grenos-console_0.3.1_amd64.deb
```

Puis « grenOS Console » dans le menu des applications. Pour tout retirer :
Réglages de la Console → Désinstaller, ou `sudo apt purge grenos-console`.
