# Signaler une faille de sécurité dans grenOS Linux

grenOS Linux est une distribution basée sur Debian trixie. Si vous découvrez une faille de sécurité dans l'un de ses composants, merci de nous le signaler afin que nous puissions protéger nos utilisateurs.

## Comment signaler une faille

**Si la faille est exploitable, ne l'ouvrez pas en issue publique.** Une issue
est lisible par tout le monde à la seconde où elle est écrite, y compris par
quelqu'un qui s'en servirait avant que le correctif n'existe. Passez par l'avis
de sécurité privé de GitHub, qui ne demande aucune adresse courriel et reste
invisible jusqu'à publication :

https://github.com/Grenofar/grenOS/security/advisories/new

Pour tout le reste — un doute, une question, un durcissement à proposer — une
issue ordinaire convient très bien :
https://github.com/Grenofar/grenOS/issues

Dans votre message, veuillez inclure :
- Une description claire et détaillée du problème rencontré.
- Les étapes permettant de reproduire la faille, si possible.
- La version de grenOS concernée.
- Les composants affectés (voir ci-dessous).

## Composants concernés

Cette procédure s'applique aux éléments suivants de grenOS Linux :
- L'image système située dans le répertoire `linux/`.
- Les programmes de grenOS, en Rust : la barre, le bureau et le panneau du son
  (`linux/natif/`), les fenêtres de `grenos-ui` (`linux/ui/`), les programmes
  sans fenêtre (`linux/outils/`), et les scripts lancés en administrateur sous
  `linux/config/includes.chroot/usr/lib/grenos/`.
- Ce qui écoute le réseau : GrenLink (`linux/outils/src/grenlink/`, port 53317)
  et grenOS Serveur (`serveur/`).
- grenOS Console (`linux/console/`) et le créateur de clé (`createur/`).
- Le dépôt APT de grenOS et sa clé de signature.
- Le site de téléchargement et la file des propositions `grenget`.

## Versions suivies

La **dernière** version publiée, et la branche `main`. Une machine grenOS se
met à jour vers la dernière (au redémarrage, avant le bureau) : un correctif
de sécurité arrive par là, pas par une image refaite pour une version ancienne.

## Ce que grenOS durcit déjà, pour situer un signalement

- un mot de passe, toujours, sur un grenOS installé : `sudo` et `polkit` le
  demandent ;
- le pare-feu `ufw` : entrant refusé, allumé au premier démarrage d'un grenOS
  neuf. Une machine installée avant le 1er janvier 2027 garde son réglage :
  l'interrupteur est dans Réglages › Sécurité ;
- GrenLink n'ouvre aucun port avant qu'on l'allume ;
- le disque chiffré (LUKS2), au choix dans l'installateur. `/boot` reste en
  clair : qui a le PC en main peut y poser un faux écran de phrase ;
- AppArmor chargé, avec les profils des paquets Debian. Ni les jeux ni Firefox
  ne sont enfermés par lui ;
- `/etc/sysctl.d/50-grenos-durcissement.conf` : SYN cookies, filtre de chemin
  inverse, redirections ICMP refusées, adresses du noyau masquées, `ptrace`
  limité aux enfants, eBPF réservé à root ;
- les mises à jour signées (dépôt grenOS signé, clé privée jamais dans l'image).

## Ce que grenOS ne protège pas, pour ne pas le croire

- **Un programme malveillant déjà lancé dans ta session peut lire le clavier**,
  donc ton mot de passe quand tu le tapes. C'est X11, le système d'affichage de
  grenOS, qui est fait ainsi : toute fenêtre peut écouter toutes les autres.
  Aucun réglage ne le ferme. Seul Wayland le ferait, et c'est le bureau entier
  qu'il faudrait refaire (la barre, le dock, openbox, le presse-papier, les
  captures). Les applications de GrenPlace sont concernées aussi.
- **Un PC pris en main allumé, ou dont on a modifié la partition `/boot`.** Le
  disque chiffré protège un PC éteint.
- **Un réseau hostile**, au-delà du pare-feu : voir `D4` dans `todo.md`.

## Ce qui est exclu

Le noyau Rust situé sous `kernel/` est abandonné depuis le 17 septembre 2026 et ne reçoit plus de mises à jour de sécurité. Toute faille découverte dans cette partie ne sera pas traitée.

## Important

- grenOS ne propose pas de programme de récompense financière (bounty) pour les signalements de sécurité.
- Nous nous efforçons de répondre rapidement, mais aucun délai de réponse n'est garanti.
- Aucune adresse courriel ni formulaire web dédié : tout passe par GitHub.
- Un avis de sécurité privé reste **invisible** tant qu'il n'est pas publié ; une issue ordinaire, elle, est publique immédiatement.

Nous vous remercions pour votre contribution à la sécurité de grenOS.
