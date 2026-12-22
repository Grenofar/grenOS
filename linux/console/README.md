# grenOS Console — le mode jeu de grenOS

Une deuxième interface de grenOS, façon console de salon : la bibliothèque de
jeux en grandes tuiles, tout à la manette (et aussi au clavier et à la
souris), un clavier virtuel AZERTY avec les accents français, tes amis Steam, la
mise en veille, le réveil par la manette, et le bureau grenOS à un bouton.

**État : version 0.8.** `app/` est l'application (Rust, Tauri,
comme `linux/ui`) ; `web/` ses pages. Dans un simple navigateur
(`apercu.py`), les mêmes pages tournent en **maquette** : lancements,
installations, veille et désinstallation y sont simulés.

## Le principe : zéro impact si on ne l'installe pas

- grenOS de base ne contient **rien** de la Console, sauf la carte « Mode
  jeu » de Paramètres (`linux/ui/src/mode_jeu.rs` et la page « Mode jeu » de `reglages.js`) :
  un bouton, et le code qui va chercher le paquet ; et, dans
  `grenos-session`, ce qui ouvre la Console à la place du bureau **si** elle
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
| Réglages → Démarrage → « grenOS Console » | `~/.config/grenos/demarrage` contient `console` ; `grenos-session` ouvre la Console **à la place** du bureau ; l'écran de connexion devient celui de la Console (`connexion-choix activer`). Revenir à « Bureau » remet l'écran de connexion de grenOS |
| Réglages → couper « Réveil par la manette » | `/etc/grenos-console/reveil-coupe`, et les ports USB reprennent leur réglage d'avant |
| Paramètres → « Désinstaller » | `apt-get purge grenos-console` : les ports USB reprennent leur réglage d'avant et l'écran de connexion de grenOS revient (prerm), dpkg retire les fichiers, le postrm efface `/run/grenos-console` et `/etc/grenos-console` ; puis `~/.local/share/fr.grenos.console`, `~/.cache/fr.grenos.console`, `~/.cache/grenos/console`, `~/.config/grenos-console` (la clé Steam) et `~/.config/grenos/demarrage` sont effacés |

Les fichiers du paquet (`paquet/construire.sh`) :

```
/usr/bin/grenos-console                               l'application (pages intégrées)
/usr/share/applications/grenos-console.desktop        son entrée dans le menu
/usr/share/icons/hicolor/512x512/apps/grenos-console.png
/usr/lib/grenos-console/reveil-parents                appelé par la règle udev
/usr/lib/grenos-console/grenos-console-reveil         le réglage, par pkexec
/usr/lib/grenos-console/session, bureau               la session sans bureau
/usr/lib/grenos-console/connexion, connexion-choix    la connexion à la manette
/usr/lib/grenos-console/maj-tout                      grenOS et la Console, par pkexec
/usr/share/xgreeters/grenos-console-connexion.desktop
/usr/lib/udev/rules.d/90-grenos-console-reveil.rules
/usr/share/polkit-1/actions/fr.grenos.console.policy
/usr/share/doc/grenos-console/README.md
```

## Démarrer sur la Console : pas de bureau

1. **La connexion** (`app/src/connexion.rs`, `web/connexion.*`) : un écran de
   connexion LightDM, au clavier virtuel ou au vrai clavier. S'il ne s'ouvre
   pas, ou s'arrête, `systeme/connexion` lance celui de grenOS
   (`lightdm-gtk-greeter`) : on peut toujours se connecter.
2. **Le chargement** (`app/src/chargement.rs`) : `grenos-session` le pose tout
   de suite ; la Console l'enlève quand sa page est dessinée. Le même anneau de
   lumière que sur la page de connexion, qui le montre dès OK ; entre les deux
   programmes, l'écran nu a la même couleur, et le chargement suit un changement
   de définition.
3. **La Console** : `systeme/session` la tient ouverte. Tombée, elle revient ;
   tombée trois fois de suite, ou quittée, le bureau s'ouvre.
4. **« Revenir sur grenOS »** : `systeme/bureau ouvrir` lance le fond, la barre
   et la touche Windows. Le bouton Xbox les referme ; les applications ouvertes
   depuis le bureau continuent.

Une Console d'avant la 0.4 n'a pas `systeme/session` : `grenos-session` garde
alors le bureau dessous, comme avant.

## Un seul chargement, puis le jeu

`app/src/suivi.rs` regarde les fenêtres (`fenetres.rs`). Après « Jouer », la
Console garde le chargement devant tout jusqu'à la fenêtre du jeu. Steam, Epic
et Heroic sont réduits dès qu'ils s'ouvrent, sauf s'ils demandent de se
connecter, ou si on les a ouverts exprès. L'anneau montre l'étape en cours et se
remplit selon le temps que ce jeu a mis la dernière fois.

**Le bouton Xbox, à tout moment du chargement**, ouvre un menu : annuler, voir ce
que fait le lanceur, attendre depuis l'accueil. Steam ou Epic ont parfois déjà
l'ordre de lancer le jeu, et rien ne permet de le reprendre : annulé, le jeu est
refermé dès qu'il apparaît (pendant trois minutes, ou jusqu'au prochain
lancement).

- **En arrière-plan** (menu du bouton Xbox, et volet) : ce qui est ouvert, à voir (A) ou à
  fermer (X). Un lanceur dont le jeu a besoin est marqué « Pour ton jeu ».
- **Le volet** (bouton Xbox pendant un jeu) est une fenêtre hors gestionnaire
  (override-redirect) qui ne prend pas le focus : le jeu ne sait pas qu'elle est
  là et reste affiché. Elle a la forme de ses deux panneaux : entre eux, il n'y a
  pas de fenêtre, donc on voit le jeu avec ou sans compositeur. La manette lui
  est réservée (EVIOCGRAB) tant qu'elle est ouverte.
- **Les gestes de la manette** viennent tous de `app/src/manette.rs`, jamais de
  l'API Gamepad de WebKit, qui croit une direction encore tenue quand la manette
  est réservée. Elle ne sert que si aucune manette n'est lisible.
- **La manette n'est qu'à la Console** tant qu'on la regarde (EVIOCGRAB) : Steam,
  ouvert derrière, en faisait une souris et des flèches de clavier, et chaque appui
  comptait deux fois. Elle est rendue dès que le jeu a l'écran.
- **Un geste, un pas** : le stick a deux seuils, une direction tenue garde son axe,
  et la croix roulée sur sa diagonale n'en envoie pas une deuxième. Une manette
  branchée ou rallumée est lue tout de suite (inotify sur `/dev/input`).
- **Win+D** (montrer le bureau) ne fait rien dans la Console : il n'y a pas de
  bureau à montrer. Il marche toujours sur le bureau grenOS.
- **Un jeu qui se réduit tout seul** en perdant le focus est remis à l'écran,
  sans lui rendre le focus (trois fois en dix secondes au plus).

## Rien n'attend le réseau

La page se dessine avec ce qui se lit sur le PC ; les amis, Discord et l'état des
applications arrivent ensuite. La bibliothèque est relue toutes les dix secondes,
mais redessinée seulement si elle a changé, chaque rangée restant où elle était.
Les questions posées sans arrêt à `flatpak` se lisent dans ses dossiers
(`systeme.rs`).

**Steam prêt d'avance** (Réglages → Démarrage et bureau, activé) : trois secondes
après l'ouverture, `steam -silent`, si un compte y est connecté. Le lancement d'un
jeu n'attend plus son démarrage.

## Jeu en cours, bouton Xbox, bureau

- Un jeu lancé depuis la Console la cache : le jeu a l'écran. Le **bouton
  Xbox** ouvre le volet par-dessus, **sans fermer le jeu** (`app/src/manette.rs` lit
  le bouton dans `/dev/input`, même quand le jeu a le focus).
- Lancer un autre jeu alors qu'un jeu est ouvert : la Console **demande**
  (« Fermer X et lancer Y », « Revenir à X », « Annuler »). Fermer : le
  groupe de processus du jeu Steam, les processus du jeu Epic ou Heroic
  (reconnus à son dossier), ou `flatpak kill`.
- Un jeu quitté depuis son propre menu : la Console revient d'elle-même.
- « Revenir sur grenOS » (une tuile de l'accueil, le menu du bouton Xbox, le volet, les
  Réglages) : la Console se cache et le bureau est là ; le bouton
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
  souris traverse, et qui a la forme exacte du dessin : on voit à travers même
  sans compositeur (il s'arrête devant un plein écran) ; XFixes dit la forme de la flèche (main, barre de texte),
  avec les images du thème pour les applications qui ne la nomment pas. Une
  vraie souris bouge : la flèche habituelle revient.
- **Le petit clavier** (`web/petit-clavier.*`) : il s'ouvre sur un clic dans
  un champ de texte, ou avec Y. Il ne prend jamais le focus ; chaque lettre
  est tapée par XTest à sa vraie place sur le clavier de la personne.
- **Discord** : ouvert, en vocal (il écoute le micro), micro coupé ou non —
  lu dans `pactl`, sans compte ni jeton.
- **Se connecter avec Discord** (`app/src/discord.rs`, Réglages → Amis et
  comptes) : le pseudo, et le serveur du volet choisi dans une liste. OAuth2 avec
  PKCE, sans clé secrète (l'application « grenOS » du portail est un « client
  public ») ; portées `identify guilds`, en lecture. Le navigateur renvoie le code
  à `http://127.0.0.1:47623/callback`, une adresse écrite dans le portail : changer
  le port ici, c'est le changer là-bas. Le jeton reste dans
  `~/.config/grenos-console/discord.json` (0600), renouvelé tout seul ;
  « Déconnecter » le révoque chez Discord. Les **amis** Discord demandent leur
  « Social SDK » (formulaire du portail, bibliothèque non libre) : pas encore.
- **Steam Big Picture** : ses écrans par les liens `steam://` (Big Picture,
  téléchargements, amis, page d'un jeu, boutique).

## Les réglages du PC

Réglages → Internet, Bluetooth, Son, Écran et Applications
(`web/parametres.js`, `app/src/parametres.rs`). Le code est **celui de
Paramètres**, inclus tel quel : `connexions.rs` et `desinstaller.rs` de
`linux/ui`, `ecran.rs`, `materiel.rs` et `reglages.rs` de `linux/outils`. Un
réglage changé ici est donc changé pour le bureau aussi.

- **Internet** : les réseaux Wi-Fi à portée, se connecter (mot de passe au
  clavier virtuel), se déconnecter, oublier.
- **Bluetooth** : ajouter, connecter, oublier un appareil ; le son et le micro
  d'un casque. Couper le Bluetooth ou déconnecter une manette demande d'abord.
- **Son** : volume (gauche et droite), couper, choisir la sortie et le micro.
- **Écran** : seulement ce que l'écran annonce. Sans « Garder » dans les 15 s,
  l'ancien réglage revient.
- **Applications** : supprimer une application ajoutée (Flatpak ou paquet), avec
  ou sans ses données. Celles de grenOS n'y sont jamais.
- Le reste s'ouvre dans la fenêtre du bureau, avec le petit rond : « Tous les
  réglages de grenOS » (Démarrage et bureau), réseau avancé, mélangeur.

`app/src/emprunts.rs` recopie les quelques fonctions de `linux/ui` dont ces
fichiers ont besoin.

## Lisibilité et confort

Taille du texte et des tuiles, contraste élevé, couleur du cadre, animations,
vibrations, vitesse de la souris. Les textes secondaires tiennent un contraste
d'au moins 6:1.

## Les amis

Rien à régler, aucune clé (`app/src/amis.rs`) :

- **Qui** : les amis du compte connecté dans Steam sur ce PC, lus dans
  `userdata/<compte>/config/localconfig.vdf`.
- **Leur présence** : la mini-fiche publique de Steam
  (`steamcommunity.com/miniprofile/<compte>`), une par ami, toutes en même temps,
  toutes les 45 s et seulement si la Console est à l'écran ; soixante au plus à la
  fois, les présents d'abord, et une pause de cinq minutes si Steam dit « trop de
  demandes ». Un profil privé y paraît hors ligne ; un ami qui cache ses jeux y est
  « en ligne », sans le jeu. C'est la limite de cette voie sans compte.
- **Écrire** (X sur un ami, sa fiche, ou le volet en jeu) :
  `steam://friends/message/…`. La discussion se place en haut, le petit clavier est
  ouvert dessous.
- **Ajouter** : son code ami au clavier virtuel ; la Console montre à qui il est,
  puis `steam://friends/add/…`. Le sien est en haut du panneau Amis.
- Une clé Web API donnée à une version d'avant la 0.8
  (`~/.config/grenos-console/steam-cle`) sert encore ; on n'en demande plus.
- Epic : la présence passe par un autre protocole, à venir.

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
- Sur le PC, Paramètres demande la dernière version `console-v…` à GitHub
  quand on clique, puis installe ce seul paquet.
- **Dans la Console** (Réglages → Mises à jour), un seul bouton fait les deux
  (`app/src/mises_a_jour.rs`, `systeme/maj-tout`) : le paquet de la Console,
  puis grenOS par `grenos-maj-preparer`, le programme de la fenêtre « Mises à
  jour » du bureau. grenOS s'installe donc au redémarrage. Une seule demande
  de mot de passe. La Console n'interroge le réseau que si on clique ; elle
  relit seulement ce que grenOS a trouvé au démarrage.

## L'alimentation

- PC éteint : il s'allume au bouton, comme un PC ordinaire. Jamais à la
  manette depuis l'arrêt complet.
- Bouton Xbox → « Mettre en veille » : `systemctl suspend`.
- En veille, le bouton Xbox (ou une autre touche) de la manette réveille le PC.
  La règle udev `systeme/90-grenos-console-reveil.rules` reconnaît une manette USB
  à son pilote (Xbox et compatibles, PlayStation, Nintendo, Steam) et les
  adaptateurs sans fil Xbox ; `reveil-parents` écrit `enabled` dans `power/wakeup` de la manette et de chaque concentrateur
  jusqu'au contrôleur USB, en notant la valeur d'avant dans
  `/run/grenos-console/reveil-avant`. `systeme/veille-reveil`, posé dans
  `/usr/lib/systemd/system-sleep/`, le refait juste avant chaque veille ; ce
  n'est pas un service. `app/src/reveil.rs` regarde si la manette branchée pourra
  réveiller le PC, et la Console prévient sinon. Le BIOS doit laisser l'USB alimenté en
  veille (« ErP » désactivé). En Bluetooth, la manette ne peut pas réveiller
  le PC.
- Vu sur un vrai PC : une manette Xbox Series en câble annonce qu'elle sait
  réveiller. Reste à voir : qu'un appui sort bien de la veille.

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
| Xbox | Début | le menu (jeu en cours, amis, recherche, bureau, veille, éteindre) ; pendant un jeu, le volet ; pendant un chargement, l'annuler ; depuis le bureau, revenir. ☰ (F1) fait pareil, pour une manette sans bouton Xbox |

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
- `web/manette.js` — la manette (lue par Rust ; l'API Gamepad dans la maquette), le
  clavier, la souris, et la navigation au focus : gauche et droite restent sur la
  ligne, haut et bas vont à ce qui est en face, et le geste inverse ramène.
- `web/clavier.js` — le clavier virtuel.
- `web/parametres.js` — les réglages du PC (Internet, Bluetooth, son, écran,
  applications).
- `web/reveil.js` — le réglage « Réveil par la manette ».
- `web/console.js` — les écrans : Accueil, Bibliothèque (catégories),
  Boutique (vitrine et rayons), Réglages, fiches, recherche, amis, menu
  rapide, guide de départ.
- `app/` — l'application : `lance.rs` et `steam_compte.rs` de `linux/ui`
  inclus tels quels, `console.rs` (version, mise à jour, désinstaller,
  réveil, veille, bureau, démarrage, jeu ouvert), `manette.rs` (le bouton
  Xbox), `amis.rs` (Steam).
- `systeme/` — la règle udev, ses deux assistants, la session, le bureau à la
  demande, l'écran de connexion et les actions polkit.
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
sh linux/console/paquet/construire.sh 0.8.0 /tmp/console
sudo apt install /tmp/console/grenos-console_0.8.0_amd64.deb
```

Puis « grenOS Console » dans le menu des applications. Pour tout retirer :
Réglages de la Console → Désinstaller, ou `sudo apt purge grenos-console`.
