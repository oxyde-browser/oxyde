# DOM core : le seul chemin de mutation

Conception de l'issue [#65](https://github.com/rutilium/oxyde/issues/65), qui applique la
règle d'or de la spécification « Extensions Wasm et API DOM native » (partie 2.3) : JavaScript,
les extensions WebAssembly, l'analyseur HTML et l'éditeur modifient l'arbre par les mêmes
fonctions d'`rutilium-dom`, qui implémentent les algorithmes du DOM Standard. Une liaison ne fait
que convertir ses arguments, appeler le core et traduire le résultat.

## Règle

- **Les contrôles du standard sont dans `rutilium-dom`.** Un refus est une `DomError` (nature +
  message). Chaque liaison la traduit : `DOMException` côté JavaScript, `dom-error` côté Wasm.
- **Un refus ne modifie rien.** Les fonctions contrôlent d'abord, modifient ensuite.
- **Le core consigne lui-même** ce qu'une mutation entraîne : enregistrements pour
  `MutationObserver`, plages et itérateurs vivants. Une liaison n'a rien à ajouter pour que la
  page voie une mutation venue d'ailleurs.
- **Ce qui exécute du code de la page reste hors du core** : scripts insérés, rappels des
  éléments personnalisés, écouteurs. Le core dit ce qui est arrivé ; la boucle d'événements
  décide quand le code s'exécute (issues #67, #68, #70).

La règle qui interdit de tenir le document pendant un appel utilisateur, et les cas de
réentrance, sont dans [`dom-reentrance.md`](dom-reentrance.md) (issue #67).

## Deux niveaux dans `rutilium-dom`

| Niveau | Fonctions | Pour qui |
|---|---|---|
| Algorithmes du standard, avec contrôle | `pre_insert`, `replace`, `pre_remove`, `move_before`, `ensure_pre_insertion_validity`, `ensure_pre_move_validity` | Les liaisons (JS, Wasm), l'éditeur |
| Algorithmes du standard, sans contrôle | `insert`, `replace_all` | Un algorithme du core ou d'une liaison qui a déjà fait le contrôle (`Range`, `textContent`) |
| Primitives de l'arène | `insert_before`, `append_child`, `detach`, `remove_children`, `insert_text` | L'analyseur HTML, dont la construction d'arbre garantit la forme du résultat ; le core lui-même |

Les primitives consignent déjà les mutations et tiennent à jour plages et itérateurs : même
l'analyseur passe donc par le chemin qui informe la page. Elles ne font aucun contrôle de
hiérarchie, et à terme les liaisons ne doivent plus les appeler.

### Erreurs

`DomError { kind: DomErrorKind, message }`. `DomErrorKind::name()` rend le nom de la
`DOMException` du standard (`HierarchyRequestError`, `NotFoundError`). Les natures s'ajoutent
au fil des lots : le lot 2 a apporté `InvalidNodeTypeError`, `IndexSizeError`,
`InvalidStateError`, `WrongDocumentError` et `NotSupportedError` ; le lot 3,
`InvalidCharacterError`, `NamespaceError`, `InUseAttributeError` et `SyntaxError`.

### Document HTML ou XML

Le document sait lui-même s'il est HTML ou XML (`set_html_document`, `is_html_document`) : la
casse des noms d'attributs en dépend, et une extension doit obtenir la même réponse que la
page. L'analyseur XML de la page et la liaison (documents créés par script, cadres) le
renseignent ; le reste de la nature d'un document (`contentType`, fenêtre) reste côté liaison.

## Inventaire : la logique DOM encore dans la liaison JavaScript

Relevé dans `crates/rutilium-content/src/script/`, au 16 décembre 2026.

| Lot | Module | Ce qui doit descendre | État |
|---|---|---|---|
| 1 | `tree.rs` | Validité avant insertion, « pre-insert », « replace », « replace all », « pre-remove », « move » | **fait** |
| 2 | `range.rs` | Algorithmes de `Range` : frontières, comparaisons, « insert », « extract », « clone », suppression, `surroundContents`, et leurs refus (module `range_ops`) | **fait** |
| 3 | `attrs.rs`, `tokens.rs` | Validation des noms, « validate and extract », attributs par nom et par espace de noms, nœuds `Attr`, `NamedNodeMap`, recherche d'espaces de noms, ensembles de jetons de `DOMTokenList` (module `attr_ops`) | **fait** |
| 4 | `dom_ops.rs`, `documents.rs` | `isEqualNode`, `compareDocumentPosition`, `insertAdjacent…`, `adoptNode`, `importNode`, opérations de `CharacterData`, `wholeText`, contrôles à la création (`createCDATASection`, `createProcessingInstruction`, `createDocumentType`) (module `node_ops`) | **fait** ; `createDocument` et `createHTMLDocument` bâtissent encore leur arbre avec les primitives |
| 5 | `script.rs`, `tree.rs` | Accesseurs qui modifient l'arbre (`textContent`, `nodeValue`, `innerHTML`, `outerHTML`), `remove()`, « convert nodes into a node », contrôle de `createElement` | **fait** ; l'analyse du balisage reste côté liaison (`rutilium-html` dépend d'`rutilium-dom`), le core reçoit le fragment analysé |
| 6 | `components.js`, `mutation.rs` | Réactions des éléments personnalisés (issue #68) ; la remise aux observateurs reste côté liaison | **fait** : le core met les réactions en file (module `reactions`), par élément, comme le standard : la file d'une opération contient des éléments, chacun avec sa file de réactions, et une définition sans rappel ne met rien en file ; `script/reactions.rs` ouvre une file autour de chaque opération du DOM et les exécute, `components.js` ne garde que définitions et constructeurs. Le contenu d'un `<template>` n'est pas mis à niveau et `content` appartient à un document sans fenêtre. Restent : la copie (`cloneNode`), les réactions d'un cadre modifié depuis une autre fenêtre, et le contenu d'un gabarit rangé dès l'analyse (il reste sous l'élément tant qu'un script n'a pas lu `content`) |
| 7 | `events.rs` | Chemin de propagation et dispatch, pour que les extensions reçoivent et émettent des événements | **en partie** : le chemin et le reciblage sont dans le core (`event_path`) ; la boucle commune a son point de contrôle unique et une seule file de tâches par page (tâches de l'hôte par `Page::queue_task`, réponses du réseau, sockets, minuteurs ; issue #70) ; le registre des écouteurs est commun aux scripts et à l'hôte (`Page::add_event_listener`, `Page::dispatch_event`). La distribution reste dans `events.rs` : elle appelle du code utilisateur, que le core ne voit pas. Restent les cibles autres que les nœuds (fenêtre) pour l'hôte |

Ce qui reste légitimement dans la liaison : conversion des arguments (« convert nodes into a
node » crée des nœuds mais par les fonctions du core), enveloppes d'objets, exécution des
scripts insérés (`scripts.rs`), et tout ce qui relève de HTML plutôt que du DOM (focus,
formulaires, cadres).

Chaque lot se mesure sur les Web Platform Tests (`dom/`, `custom-elements/`, `shadow-dom/`),
sans régression : voir l'issue #82.

## Test d'architecture

Un module de liaison ne contient aucune logique DOM. Deux signes vérifiables par recherche dans
`crates/rutilium-content/src/script/` :

1. aucun nom de `DOMException` de mutation écrit en dur (`HierarchyRequestError`…) : le nom
   vient de `DomErrorKind::name()` ;
2. aucun appel aux primitives de l'arène (`insert_before`, `detach`…) : seulement aux
   algorithmes du standard.

Après le lot 5, les deux signes sont vrais pour `tree.rs`, `range.rs`, `attrs.rs`,
`tokens.rs` et `dom_ops.rs`. Il reste, hors des lots 6 et 7 :

- `documents.rs` et `frames.rs` bâtissent l'arbre d'un document neuf (`createDocument`,
  `createHTMLDocument`, `DOMParser`, contenu d'un cadre) avec les primitives, comme l'analyseur ;
- `script.rs` écrit `document.title` avec les primitives (HTML, pas DOM) et lève lui-même
  `SyntaxError` pour un sélecteur invalide et `SecurityError` pour `history` ;
- `events.rs` et `storage.rs` lèvent chacun une exception propre à leur API.
