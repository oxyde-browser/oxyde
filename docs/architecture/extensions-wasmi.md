# Extensions : intégration de wasmi

Issue #80, suivi #64. Ce document dit ce qui est intégré, ce que wasmi ne
fait pas, le repli retenu pour le Component Model, et ce que mesure le banc.

## Ce qui est intégré

Le crate `rutilium-ext` embarque wasmi 2.0.6, sans ses fonctionnalités par
défaut. Trois sont activées :

| Fonctionnalité | Pourquoi |
|---|---|
| `std` | Rutilium ne vise pas de plateforme sans bibliothèque standard. |
| `validate` | Sans elle, wasmi n'offre que `Module::new_unchecked`, qui est `unsafe` : un module reçu d'un tiers doit être validé. |
| `auto-dispatch` | Sans elle, wasmi enchaîne ses instructions par appels terminaux même dans une compilation de débogage, où le compilateur ne les élimine pas : une boucle Wasm fait alors déborder la pile de l'hôte. Avec elle, wasmi se replie sur une boucle dans ce cas. |

Laissées de côté : `wat` (le texte WebAssembly ne sert qu'aux tests, par le
crate `wat` en dépendance de développement), `memory64`, `simd`.

Dépendances que wasmi apporte à `rutilium-ext` : `wasmi_core`, `wasmi_ir`,
`wasmi_collections`, `wasmparser`, `spin`, `libm`, `bitflags`. Toutes en
Rust ; `cargo deny check` les accepte (interdits, licences, sources).

Une `Extension` est une instance : un magasin wasmi, une table de handles,
des limites.

- **Carburant.** Chaque appel (`Extension::call`) repart avec
  `Limits::fuel_per_call` (50 millions par défaut). À l'épuisement, l'appel
  s'arrête avec `ExtensionError::OutOfFuel` ; l'instance reste utilisable.
- **Mémoire.** La mémoire linéaire ne grandit pas au-delà de
  `Limits::memory_bytes` (16 Mio par défaut) : `memory.grow` rend -1.
  Une seule mémoire, une seule instance par magasin.
- **Document.** L'hôte prête le document le temps de l'appel, comme le
  moteur de scripts : l'extension ne garde aucune référence, seulement des
  handles, refusés après une navigation.
- **Arrêt en cours de route.** Ce qu'une extension a modifié avant de
  s'arrêter reste dans le document : chaque fonction hôte est une
  opération entière du DOM core, donc l'arbre reste cohérent.

Le budget de carburant par tâche et ce qui suit un dépassement relèvent du
modèle de thread (`extensions-modele-thread.md`, issue #71) : ici, le budget
est par appel.

## Component Model et WIT

**État.** wasmi exécute des modules WebAssembly, pas des composants. Sa
liste de propositions prises en charge (README de la version 2.0.6) ne
cite pas le Component Model, ni comme fait ni comme prévu, et un composant
est refusé au chargement (test `a_component_is_refused_at_load`). Les
types d'interface (`resource`, `borrow<node>`, `string`, `result`)
n'existent donc pas à la frontière : seuls passent des entiers et des
flottants.

**Repli retenu.** WIT reste la description de l'interface (issue #74),
mais l'extension est un module, et la frontière est écrite à la main dans
les termes que le Component Model utiliserait lui-même une fois abaissé :

| Type WIT | À la frontière |
|---|---|
| `resource node`, `borrow<node>` | handle, un `i64` positif (index et génération) |
| `string` | adresse et longueur en octets, UTF-8, dans la mémoire `memory` |
| `result<_, error>` | `i32` : 0, ou le code d'erreur |
| `result<node, error>` | `i64` : le handle, ou l'opposé du code d'erreur |

Deux écarts avec l'abaissement canonique, voulus : le handle porte une
génération (un handle rendu ne désigne jamais un autre nœud), et les
résultats reviennent dans la valeur de retour plutôt que par une zone de
retour en mémoire, ce qui évite une écriture par appel.

Conséquences : les liaisons côté extension (Rust, puis d'autres langages)
sont à écrire ou à générer depuis le WIT par un outil du projet, et un
composant produit par `wit-bindgen` ne se charge pas tel quel. Si wasmi
prend un jour les composants en charge, ou si un autre runtime est retenu,
le WIT ne change pas : seule la couche de liaison est remplacée.

## Mesures

`cargo run --release -p rutilium-bench -- extensions`, hors du rapport
publié. Relevé du 2026-12-26 sur une machine de développement (4 cœurs,
Linux) ; les ordres de grandeur comptent, pas les chiffres.

| Démarrage (des octets à l'instance prête) | Taille | Temps |
|---|---|---|
| Module du banc, 5 imports, 6 fonctions | 608 octets | 13 µs |
| 1 000 fonctions | 20 Ko | 0,25 ms |
| 10 000 fonctions | 211 Ko | 2,6 ms |

| Passage de la frontière | Par passage | Par seconde |
|---|---|---|
| `release` d'un handle refusé (l'appel le plus court) | 19 ns | 53 millions |
| `document` puis `release` (deux appels) | 43 ns | 23 millions |
| `set_attribute`, deux chaînes lues | 67 ns | 15 millions |
| `create_element`, `append_child`, `release` (trois appels) | 147 ns | 7 millions |

Le démarrage est proportionnel à la taille du module, autour de 12 ns par
octet. Un passage de frontière coûte une vingtaine de nanosecondes avant
tout travail sur le DOM.

## Limites connues

- Six fonctions hôtes, de quoi prouver le chemin ; le reste de
  l'interface est décrit dans `crates/rutilium-ext/wit/dom.wit` (issue #74).
- Capacités et droit par document : voir `extensions-capacites.md`
  (#76). Pas d'API par lots (#75), pas d'événements vers l'extension.
- Le moteur wasmi est créé par instance ; le partager entre extensions
  est à mesurer quand il y en aura plusieurs.
- Les réactions des éléments personnalisés et les observateurs s'exécutent
  quand l'appel de l'extension passe par une tâche de la page
  (`Page::queue_task`), à son point de contrôle ; les tests croisés de
  `crates/rutilium-content/tests/extensions.rs` le vérifient (issue #84).
  Les rappels ne s'exécutent donc pas entre deux fonctions hôtes d'un même
  appel, comme ils le feraient entre deux opérations d'un script.
- Aucune mesure sous Windows, la cible du navigateur.
