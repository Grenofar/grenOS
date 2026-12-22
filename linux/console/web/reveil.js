// grenOS Console — « Réveil par la manette ».
//
// Ce que la personne veut : le PC s'allume comme toujours au bouton du
// boîtier, mais quand il est EN VEILLE, appuyer sur une touche de la manette
// le réveille — comme une console. (Depuis l'arrêt complet, non : la carte
// mère n'écoute pas l'USB, et c'est voulu.)
//
// COMMENT C'EST FAIT (rien de tout ça ne tourne dans la maquette) :
//
// 1. Rien avant l'installation du mode jeu. La règle udev, l'assistant et
//    l'action polkit arrivent avec le paquet grenos-console (voir
//    ../systeme/ et ../paquet/), et partent avec lui.
//
// 2. La règle 90-grenos-console-reveil.rules reconnaît une manette USB ou un
//    adaptateur sans fil à son pilote (xpad, xone, playstation, nintendo,
//    hid-steam), plus quelques modèles Xbox et PlayStation connus. Pour
//    chacun, s'il sait réveiller, `reveil-parents` écrit `enabled` dans son
//    power/wakeup ET dans celui de chaque concentrateur au-dessus, jusqu'au
//    contrôleur USB : sinon le signal s'arrête en chemin. Il note la valeur
//    d'avant dans /run/grenos-console/reveil-avant.
//    Juste avant chaque veille, /usr/lib/systemd/system-sleep/
//    grenos-console-reveil remet ce réglage, si quelque chose l'a défait.
//    En Bluetooth, pas de périphérique USB à réveiller : la fiche le dit.
//
// 3. Activé dès l'installation. Ce réglage le coupe ou le remet par
//    `pkexec /usr/lib/grenos-console/grenos-console-reveil desactiver|activer`
//    (action polkit fr.grenos.console.reveil) : « desactiver » rend aux ports
//    leur valeur d'avant et pose /etc/grenos-console/reveil-coupe.
//
// 4. Désinstaller : le prerm rend les valeurs d'avant, dpkg retire la règle,
//    le postrm efface /run/grenos-console (et /etc/grenos-console à la purge).
//
// 5. Ce qui ne dépend pas de grenOS : le BIOS doit laisser l'USB alimenté en
//    veille (« ErP » désactivé, « Power on by USB » activé selon les cartes).
//    Depuis l'arrêt complet, le PC s'allume au bouton, et seulement au bouton.
//
// Ce que la manette branchée peut vraiment faire se lit dans /sys :
// `console_reveil_pret` (../app/src/reveil.rs).
"use strict";
(function () {
  const CLE = "console.reveil-manette";

  /** « Vendor: 045e Product: 0b12 » (Chromium) ou « 045e-0b12-… » (Firefox). */
  function identifiantsUsb(idManette) {
    let m = /Vendor:\s*([0-9a-f]{4})\s+Product:\s*([0-9a-f]{4})/i.exec(idManette || "");
    if (!m) m = /^([0-9a-f]{4})-([0-9a-f]{4})-/i.exec(idManette || "");
    return m ? { vendeur: m[1].toLowerCase(), produit: m[2].toLowerCase() } : null;
  }

  const CONNUS = {
    "045e:0b12": "Manette Xbox Series X|S (câble USB)",
    "045e:0b13": "Manette Xbox Series X|S (Bluetooth)",
    "045e:02d1": "Manette Xbox One (câble USB)",
    "045e:02dd": "Manette Xbox One (câble USB)",
    "045e:02ea": "Manette Xbox One S (câble USB)",
    "045e:02fd": "Manette Xbox One S (Bluetooth)",
    "045e:0b20": "Manette Xbox One S (Bluetooth)",
    "045e:02e3": "Manette Xbox Elite (câble USB)",
    "045e:0b00": "Manette Xbox Elite 2 (câble USB)",
    "045e:0b05": "Manette Xbox Elite 2 (Bluetooth)",
    "045e:0b22": "Manette Xbox Elite 2 (Bluetooth)",
    "045e:02fe": "Adaptateur sans fil Xbox",
    "045e:02e6": "Adaptateur sans fil Xbox (ancien)",
    "054c:0ce6": "Manette DualSense",
    "054c:0df2": "Manette DualSense Edge",
    "054c:05c4": "Manette DualShock 4",
    "054c:09cc": "Manette DualShock 4",
    "057e:2009": "Manette Switch Pro",
  };
  const BLUETOOTH = new Set(["045e:0b13", "045e:02fd", "045e:0b20", "045e:0b05", "045e:0b22"]);

  function decrire(gamepad) {
    const usb = identifiantsUsb(gamepad.id);
    const cle = usb ? `${usb.vendeur}:${usb.produit}` : null;
    const nomBrut = (gamepad.id || "Manette").replace(/\s*\(.*\)\s*$/, "").replace(/^[0-9a-f]{4}-[0-9a-f]{4}-/i, "");
    return {
      usb, cle,
      nom: (cle && CONNUS[cle]) || nomBrut || "Manette",
      // Une manette sans fil en Bluetooth ne passe pas par un port USB.
      possible: !!usb && !BLUETOOTH.has(cle),
    };
  }

  // Prises par leur pilote HID ; les autres par l'interface USB (xpad, xone).
  const HID = { "054c": "playstation", "057e": "nintendo", "28de": "hid-steam" };

  /** La ligne de 90-grenos-console-reveil.rules qui prend cette manette. */
  function regle(usb) {
    if (!usb) return "";
    return [
      "# /usr/lib/udev/rules.d/90-grenos-console-reveil.rules (paquet grenos-console)",
      HID[usb.vendeur]
        ? `SUBSYSTEM=="hid", KERNEL=="0003:*", DRIVER=="${HID[usb.vendeur]}", \\`
        : `SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_interface", DRIVER=="xpad|xone*", \\`,
      `  RUN+="/usr/lib/grenos-console/reveil-parents /sys%p"`,
      "# reveil-parents : power/wakeup = enabled, de la manette au contrôleur USB",
    ].join("\n");
  }

  window.reveil = {
    identifiantsUsb,
    decrire,
    regle,
    // Activé dès l'installation du mode jeu : coupé seulement si on le demande.
    get actif() { return localStorage.getItem(CLE) !== "0"; },
    /** Dans la maquette : retenu dans le navigateur, rien n'est écrit. */
    async changer(actif, usb) {
      const r = await window.pont.appeler("console_reveil_manette", { actif });
      localStorage.setItem(CLE, actif ? "1" : "0");
      return r;
    },
  };
})();
