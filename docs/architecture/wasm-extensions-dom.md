# Extensions Wasm et API DOM native

Spécification d'architecture : comment les extensions d'Oxyde, écrites en WebAssembly, lisent et
modifient le DOM des pages sans passer par JavaScript, et ce que cela impose au DOM, à la boucle
d'événements et aux liaisons.

Le suivi du travail se fait dans les issues GitHub listées en [partie 4](#4-travail-à-faire).
L'état du dépôt au moment de la rédaction, et ce qui le sépare de cette cible, est en
[partie 5](#5-point-de-départ-dans-le-dépôt).

## 1. Décisions actées

- Extensions écrites en **WebAssembly** (modèle Zed), pas en JS comme Chrome/Edge.
- Runtime Wasm embarqué, avec une préférence pour **wasmi** côté extensions.
- **Moteur JS maison** (`oxyde_js`, réécriture de V8 en Rust), nécessaire pour la compatibilité
  avec le web existant.
- DOM = **arbre en Rust**, propriété du navigateur, avec **deux points d'entrée** : JS (pages) et
  Wasm (extensions), plus le parseur HTML et l'éditeur.
- Les extensions peuvent lire et modifier le DOM de **n'importe quel site JS**, comme les content
  scripts de Chrome, sans couche JS intermédiaire.

## 2. Fonctionnalités cibles

### 2.1 API DOM native pour Wasm

- Appel direct `Wasm → fonction hôte Rust → DOM`, sans glue JS (contrairement à wasm-bindgen dans
  Chrome/Firefox).
- Chaînes **UTF-8** sans transcodage si le DOM stocke de l'UTF-8.
- **Handles** `NodeId` (`u32` + génération) dans un slab côté hôte : pas de GC partagé, handle
  périmé détectable.
- Interface en **WIT / Component Model** (`resource node`, `borrow<node>`), avec bindings générés
  pour plusieurs langages.
- **API par lots** : command buffer en mémoire linéaire, appliqué en un seul appel.
- Erreurs exposées en `result<_, dom-error>`.

Exemple WIT :

```wit
interface dom {
  resource node {
    query-selector: func(sel: string) -> option<node>;
    set-text: func(text: string);
    set-attribute: func(name: string, value: string);
    append-child: func(child: borrow<node>);
  }
  document: func() -> node;
}
```

### 2.2 Sécurité par capacités

- Une extension n'accède qu'aux interfaces fournies à l'instanciation : sans `network`, aucune
  requête n'est possible, par construction.
- Permissions fines, par exemple « lecture du DOM du domaine X, sans écriture ». C'est plus strict
  que le Manifest V3.
- **Pont Wasm ↔ moteur JS** (`window.*`, fonctions de la page) : capacité **séparée**, opt-in.
- **Shadow DOM fermé** accessible aux extensions (équivalent de
  `chrome.dom.openOrClosedShadowRoot`), derrière une permission.
- Isolation de type *isolated world* ; les événements reçus exposent `isTrusted`.
- Installation depuis un lien de dépôt public.

### 2.3 Cohérence JS + Wasm

**Règle d'or : un seul chemin de mutation.** JS, Wasm, le parseur et l'éditeur passent par les
mêmes fonctions du core (`insert`, `remove`, `set_attribute`…), qui implémentent les algorithmes
de la spec DOM. Les bindings ne touchent jamais l'arbre.

| Couche | Garantit |
|---|---|
| DOM core | Invariants de l'arbre (`HierarchyRequestError`…), file des `MutationRecord`, mise à jour des `Range` / `NodeList` / `HTMLCollection` live / `NodeIterator`, réactions des custom elements, invalidation style/layout, dispatch des événements |
| Event loop | Ordre et atomicité ; une tâche Wasm = une tâche ; microtask checkpoint après chaque tâche ; un seul thread modifie le DOM |
| Bindings JS | Cache de wrappers (un nœud = un objet JS), intégration au GC JS, exceptions |
| Bindings Wasm | Slab de handles + générations, permissions par extension et par domaine, conversion des erreurs |

Test d'architecture : si un binding contient de la logique DOM, quelque chose a fui du core.

### 2.4 Runtimes

- **wasmi** (interpréteur) pour les extensions : démarrage instantané, léger.
- Le **Wasm des pages web** demande un runtime JIT/AOT (type Wasmtime/Cranelift) ou un runtime à
  paliers.

## 3. Risques

| Risque | Parade |
|---|---|
| **Réentrance / panic `RefCell`** : une mutation déclenche du code utilisateur (`connectedCallback`…) qui modifie le DOM | Aucun emprunt actif pendant un appel utilisateur : muter, relâcher, mettre en file, exécuter (*custom element reaction stack*). Étudier `script` de Servo |
| Courses JS/Wasm hors de l'event loop | Toutes les tâches Wasm passent par l'event loop, un seul thread DOM |
| Mutations invisibles pour la page (`MutationObserver` muets) | Chemin de mutation unique dans le core |
| Identité des wrappers JS (`a !== a`) | Cache de wrappers indexé par `NodeId` |
| Frameworks à DOM virtuel qui écrasent les modifications | Simuler de vrais événements ; insérer à côté des nœuds gérés ; documenter pour les développeurs d'extensions |
| Coût des traversées de frontière | API par lots |
| Performance de wasmi | wasmi réservé aux extensions ; JIT/AOT pour les pages |
| Pont vers le moteur JS = surface d'attaque | Capacité séparée, opt-in, auditée |
| Événements forgés par la page | `isTrusted` |
| API DOM propriétaire | Les pages restent sur les API Web IDL standard via le moteur JS |

## 4. Travail à faire

Issue de suivi : [#64](https://github.com/oxyde-browser/oxyde/issues/64). Les cases sont cochées là-bas ; cette liste sert de table des matières.

**Architecture DOM**

- [ ] [#65](https://github.com/oxyde-browser/oxyde/issues/65) Concevoir le DOM core comme seul chemin de mutation
- [ ] [#66](https://github.com/oxyde-browser/oxyde/issues/66) Choisir la représentation des chaînes du DOM (UTF-8 natif, interop UTF-16 pour JS)
- [ ] [#67](https://github.com/oxyde-browser/oxyde/issues/67) Modèle de propriété de l'arbre sans emprunt actif pendant les callbacks (réentrance)
- [ ] [#68](https://github.com/oxyde-browser/oxyde/issues/68) Implémenter la custom element reaction stack et la file des MutationRecord
- [ ] [#69](https://github.com/oxyde-browser/oxyde/issues/69) Étudier l'architecture `script` de Servo

**Event loop**

- [ ] [#70](https://github.com/oxyde-browser/oxyde/issues/70) Event loop unique (tâches, microtâches, checkpoint) commune à JS et Wasm
- [ ] [#71](https://github.com/oxyde-browser/oxyde/issues/71) Modèle de thread des extensions (instance isolée + appels vers le thread principal, ou messages)

**Bindings**

- [ ] [#72](https://github.com/oxyde-browser/oxyde/issues/72) Bindings JS : cache de wrappers par NodeId, intégration au GC
- [ ] [#73](https://github.com/oxyde-browser/oxyde/issues/73) Bindings Wasm : slab de handles u32 + génération, conversion des erreurs
- [ ] [#74](https://github.com/oxyde-browser/oxyde/issues/74) Rédiger l'interface WIT `dom` (node, document, events)
- [ ] [#75](https://github.com/oxyde-browser/oxyde/issues/75) Concevoir l'API par lots (format du command buffer)

**Extensions & sécurité**

- [ ] [#76](https://github.com/oxyde-browser/oxyde/issues/76) Modèle de capacités (DOM lecture/écriture par domaine, network, storage, pont JS, shadow DOM fermé)
- [ ] [#77](https://github.com/oxyde-browser/oxyde/issues/77) Format du manifeste + installation depuis un dépôt public
- [ ] [#78](https://github.com/oxyde-browser/oxyde/issues/78) Isolation : isTrusted, événements simulés par l'extension
- [ ] [#79](https://github.com/oxyde-browser/oxyde/issues/79) Guide des bonnes pratiques face aux frameworks à DOM virtuel

**Runtimes**

- [ ] [#80](https://github.com/oxyde-browser/oxyde/issues/80) Intégrer wasmi pour les extensions
- [ ] [#81](https://github.com/oxyde-browser/oxyde/issues/81) Choisir le runtime du Wasm des pages web (JIT/AOT ou à paliers)

**Tests**

- [ ] [#82](https://github.com/oxyde-browser/oxyde/issues/82) Brancher les web-platform-tests (WPT) sur le core via le moteur JS
- [ ] [#83](https://github.com/oxyde-browser/oxyde/issues/83) Tests des bindings Wasm : handles périmés, permissions, erreurs
- [ ] [#84](https://github.com/oxyde-browser/oxyde/issues/84) Tests de réentrance et de cohérence croisée (mutation Wasm → MutationObserver JS, identité des wrappers)

## 5. Point de départ dans le dépôt

Relevé du 16 décembre 2026, pour situer chaque tâche par rapport au code existant.

| Sujet | Aujourd'hui | Écart avec la cible |
|---|---|---|
| Arbre | `oxyde_dom` : arène `Vec<Node>`, liens par `NodeId`, pas de `Rc<RefCell<_>>` | Le risque de panic `RefCell` ne se pose pas sous cette forme ; la réentrance reste à traiter (appel utilisateur pendant qu'un `&mut Document` est tenu) |
| `NodeId` | `u32` seul ; les nœuds ne quittent jamais l'arène, donc un identifiant ne périme pas | La génération se joue dans le slab de handles des bindings Wasm, pas forcément dans `NodeId` |
| Chaînes | `String` UTF-8 dans le core ; les décalages UTF-16 (`substringData`, `Range`) sont convertis à la volée | Conforme à la cible ; reste à trancher le coût des conversions côté JS |
| Chemin de mutation | `oxyde_dom` consigne déjà les `Mutation` et tient à jour `LiveRange` et itérateurs | Les contrôles de la spec (`HierarchyRequestError`…) sont dans `oxyde_content/src/script/` : de la logique DOM vit dans le binding JS |
| Custom elements | Réactions écrites en JS (`script/components.js`), déclenchées par un observateur en fin de tâche | À descendre dans le core, avec une vraie pile de réactions |
| Wrappers JS | Cache `HashMap<u32, ObjId>` par nœud | Les enveloppes ne sont jamais libérées tant que la page vit : intégration au GC à faire |
| Event loop | Tâches et micro-tâches pilotées depuis `oxyde_content` (`run_microtasks` après chaque tâche) | À isoler pour qu'une tâche Wasm y entre au même titre qu'une tâche JS |
| WPT | `oxyde_wpt` tourne déjà sur `dom/` à travers `oxyde_js` ([conformance/wpt.md](../../conformance/wpt.md)) | Sert de filet pendant le déplacement de la logique vers le core |
| WebAssembly | Aucun runtime dans le workspace | Tout est à faire ; toute dépendance doit passer `cargo deny check` (règle « 100 % Rust ») |
| Feuille de route | L'étape P prévoit « Extensions (WebExtensions, Manifest V3) », l'étape L « WebAssembly » | La décision 1 remplace le modèle WebExtensions : [FEUILLE-DE-ROUTE.md](../FEUILLE-DE-ROUTE.md) est à aligner |
