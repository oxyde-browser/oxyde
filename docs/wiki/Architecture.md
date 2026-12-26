# Architecture

Rutilium reprend le découpage de Chromium, un crate par bloc.

## La chaîne de rendu

```
octets ─ sagenite ─▶ rutilium-html ─▶ rutilium-dom ─▶ brookite ─▶ rutilium-layout ─▶ rutilium-paint ─▶ rutilium-gpu
```

1. `sagenite` va chercher les octets (HTTP/1.1, HTTP/2, TLS, cookies).
2. `rutilium-html` les analyse selon le standard WHATWG et construit l'arbre.
3. `rutilium-dom` porte l'arbre, en arène ; les scripts le modifient.
4. `brookite` analyse les feuilles de style et calcule la cascade.
5. `rutilium-layout` met en page (blocs, flex, grille, tableaux, flottants, positionnement) ;
   `rutilium-text` met le texte en forme avec Parley, HarfRust et ICU4X.
6. `rutilium-paint` produit une liste d'affichage.
7. `rutilium-gpu` la rastérise avec Vello sur wgpu (Direct3D 12) ; `rutilium-compositor` applique
   le défilement à la composition, sans attendre la page.

`rutilium-content` orchestre cette chaîne pour une page et expose le DOM aux scripts.

## JavaScript

`anatase` est écrit pour Rutilium : analyseur, bytecode à registres, interpréteur,
ramasse-miettes à marquage et balayage, modules, moteur d'expressions rationnelles. Il n'y a
pas encore de compilation à la volée ni de WebAssembly.

`rutilium-bindings` génère les interfaces du DOM à partir de fichiers Web IDL.

## Processus

- Le **processus navigateur** tient la fenêtre, l'interface (`rutilium-ui`), le profil
  (`rutilium-storage`) et la composition.
- Un **processus de rendu par onglet**, voué à un site, charge, scripte, met en page et peint
  la page. Il n'ouvre ni fichier ni connexion : il demande tout au navigateur.
- Un **processus réseau** porte HTTP, TLS et les cookies.

Ils se parlent par `rutilium-ipc` (messages typés, tout message reçu étant tenu pour hostile) et
les processus enfants sont lancés par `rutilium-sandbox` : jeton restreint, intégrité basse,
objet de travail. Ce n'est pas encore un `AppContainer`, il n'y a pas de processus GPU, et les
cadres d'un autre site vivent dans le processus de leur page.

## Règles de construction

- Aucune dépendance C ou C++ compilée ; seules les API du système passent, par `windows-rs`
  et `windows-sys`. `cargo deny check` le vérifie.
- `unsafe` est interdit partout, sauf dans `rutilium-sandbox` et `rutilium-platform`, qui appellent
  Win32 et où chaque bloc est justifié.
- Chaque crate liste ses écarts dans son en-tête, sous « LIMITES CONNUES ».

## Extensions

Les extensions de Rutilium seront des modules WebAssembly qui accèdent au DOM par des fonctions
hôtes Rust, sans couche JavaScript. La spécification est le document
`docs/architecture/wasm-extensions-dom.md` du dépôt. Rien n'en est encore livré.
