# grenOS Console — le mode jeu de grenOS

Une deuxième interface de grenOS, façon console de salon : la bibliothèque de
jeux en grandes tuiles, tout à la manette (et aussi au clavier et à la
souris), un clavier virtuel AZERTY avec les accents français, la mise en
veille, et le réveil par la manette.

**État : maquette.** L'interface tourne dans un navigateur ; les lancements,
installations, la veille et la désinstallation y sont **simulés**.

## Le principe : zéro impact si on ne l'installe pas

- grenOS de base ne contient **rien** de la Console, sauf la carte « Mode
  jeu » de Paramètres (`parametres/carte-mode-jeu.js`, pas encore branchée) :
  un bouton, et le code qui va chercher le paquet.
- Rien de ce dossier n'entre dans `linux/config/includes.chroot`, dans le
  paquet `grenos-desktop` ou dans l'ISO.
- Tant qu'on ne clique pas « Installer » : aucun paquet, aucun fichier, aucun
  service, aucune règle udev, rien au démarrage, aucun appel réseau.
- Le paquet est stocké **uniquement sur GitHub** : un fichier
  `grenos-console_<version>_all.deb` et son `SHA256SUMS`, attachés à une
  version publiée du dépôt `Grenofar/grenOS` (étiquette `console-v<version>`).
  Rien n'est hébergé ailleurs (ni Supabase, ni Vercel).
- **Désinstaller** (dans Paramètres, et aussi dans les Réglages de la Console)
  remet le PC exactement comme avant.

## Installer, désinstaller : ce qui se passe

| Étape | Ce qui arrive sur le PC |
|---|---|
| grenOS installé, Console pas installée | rien |
| Paramètres → « Installer grenOS Console » | téléchargement depuis `github.com/Grenofar/grenOS/releases/download/…` dans `~/.cache/grenos/console/`, somme SHA-256 vérifiée, `apt-get install ./…deb`, puis le `.deb` téléchargé est effacé |
| Paquet installé | les fichiers de la liste ci-dessous ; la règle de réveil s'applique à la manette déjà branchée. **Aucun service, aucun démarrage automatique** : la Console ne tourne que quand on l'ouvre |
| Réglages → couper « Réveil par la manette » | `/etc/grenos-console/reveil-coupe`, et les ports USB reprennent leur réglage d'avant |
| Paramètres → « Désinstaller » | `apt-get purge grenos-console` : les ports USB reprennent leur réglage d'avant (prerm), dpkg retire les fichiers, le postrm efface `/run/grenos-console` et `/etc/grenos-console` ; puis `~/.local/share/grenos-console`, `~/.cache/grenos-console` et `~/.cache/grenos/console` sont effacés |

Les fichiers du paquet (`paquet/construire.sh`) :

```
/usr/share/grenos-console/web/…                       l'interface
/usr/lib/grenos-console/reveil-parents                appelé par la règle udev
/usr/lib/grenos-console/grenos-console-reveil         le réglage, par pkexec
/usr/lib/udev/rules.d/90-grenos-console-reveil.rules
/usr/share/polkit-1/actions/fr.grenos.console.policy
/usr/share/doc/grenos-console/README.md
```

Prochaine étape : la fenêtre (Tauri, comme `linux/ui`) qui affiche `web/` en
plein écran, et son entrée dans le menu des applications, à ajouter au
paquet. Toujours pas d'autostart : on ouvre la Console quand on veut.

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
| Menu (☰) | F1 | menu rapide : accueil, recherche, réglages, bureau, veille, éteindre |
| Xbox | Début | accueil |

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
- `web/console.js` — les écrans : Accueil, Bibliothèque, Boutique, Réglages,
  fiches de jeu, recherche, menu rapide.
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
Le serveur ne fait que lire : `web/`, le catalogue `jeux.json` de GrenLaunch
et la police de l'interface.
