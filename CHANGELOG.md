# Journal des modifications

Ce qui change pour qui utilise Rutilium (Oxyde jusqu'à la version 0.1.0-alpha.1), version par
version. Le format suit
[Keep a Changelog](https://keepachangelog.com/fr/1.1.0/) ; les numéros suivent le versionnage
sémantique, avec des préversions `alpha.N` tant que le palier alpha de la
[feuille de route](docs/FEUILLE-DE-ROUTE.md) n'est pas atteint.

Les chiffres cités sont ceux des rapports de `conformance/` et de `docs/BANCS.md` au moment de
la version.

## À venir

### Ajouté

- Logo de Rutilium : icône de l'exécutable et de la fenêtre sous Windows, symbole dans la barre
  de titre et sur l'écran de bienvenue, à la place du symbole provisoire.
- Révocation des certificats : la liste de révocation (CRL) désignée par le certificat du
  serveur est consultée avant tout envoi, et un certificat révoqué est refusé
  (`NET::ERR_CERT_REVOKED`). Échec doux ; les intermédiaires ne sont pas contrôlés.
- Global Privacy Control : chaque requête porte `Sec-GPC: 1` et
  `navigator.globalPrivacyControl` vaut `true`.
- Documentation du dépôt : README refait, guide de contribution, politique de sécurité, pages
  du wiki dans `docs/wiki/`, méthode de publication dans `docs/RELEASES.md`.

### Modifié

- Le projet s'appelle désormais Rutilium. L'exécutable devient `rutilium`, l'en-tête
  `User-Agent` annonce `Rutilium/0.1`, la variable de journal devient `RUTILIUM_JOURNAL` et
  l'archive de publication `rutilium-<version>-windows-x86_64`. Le moteur JavaScript s'appelle
  `anatase`, le moteur de style `brookite`, la pile réseau `sagenite` ; les autres crates
  prennent le préfixe `rutilium-`.
- Le profil se range dans `%LOCALAPPDATA%\Rutilium\Profil`. Au premier lancement, le profil
  tenu sous l'ancien nom (`%LOCALAPPDATA%\Oxyde\Profil`) y est copié : session, historique,
  favoris et réglages sont repris, et l'ancien dossier reste en place, intact. Si la copie
  échoue ou si l'ancien profil est encore en cours d'écriture, la fenêtre s'ouvre sans profil
  et la reprise est retentée au lancement suivant.

### Corrigé

- Les onglets fermés récemment ne sont plus oubliés au démarrage quand la session précédente
  n'avait plus d'onglet ouvert : Ctrl Maj T les rouvre toujours.

## 0.1.0-alpha.1 — non publiée

État de la branche principale au 16 novembre 2026. Première préversion prévue ; Windows
seulement.

### Pages

- Analyse du HTML selon le standard WHATWG ; CSS avec cascade, transformations, transitions
  et animations (`@keyframes`).
- Mise en page : blocs, flux en ligne, flex, grille, tableaux, flottants, positionnement
  (dont `sticky`), cadres (`<iframe>`) dessinés, SVG.
- Images PNG, JPEG, WebP et GIF.
- JavaScript par le moteur maison `oxyde_js` : scripts classiques et modules, `Temporal`.
- DOM scriptable, formulaires, `fetch`, `XMLHttpRequest`.

### Navigateur

- Onglets, onglets épinglés, espaces, vue scindée, onglets verticaux ou horizontaux.
- Historique, favoris, paramètres, palette de commandes, recherche dans la page.
- Navigation privée ; reprise de la session ; premier lancement avec reprise des favoris de
  Chrome ou d'Edge.
- Un processus de rendu par onglet, voué à un site, dans un bac à sable Windows ; processus
  réseau à part ; écran « Cet onglet a planté ».

### Mesures

- test262 : 48 357 tests réussis sur 48 795 (99,1 %).
- Web Platform Tests : `dom/` 533 fichiers entièrement réussis sur 736 (72,4 %) ; `html/`
  2 398 sur 7 308 (32,8 %) ; tests de référence de `css/` 3 485 sur 7 210 (48,3 %).
- Sites de référence : 19 pages d'accueil lisibles et 13 partielles sur 50.
- TLS (badssl.com) : 18 contrôles conformes sur 19.

### Limites connues

- Beaucoup de sites courants ne s'affichent pas encore correctement.
- Cookies en mémoire seulement ; pas de téléchargements, de mots de passe ni d'impression.
- Bac à sable sans `AppContainer` ; révocation des certificats non vérifiée.
- Pas de `<audio>` ni de `<video>`, pas de WebAssembly, pas d'extensions.
- Exécutable non signé, sans installateur ni mises à jour automatiques.
