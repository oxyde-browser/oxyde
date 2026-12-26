# Étude : l'architecture `script` de Servo

Issue #69 (suivi : #64). Cette note répond à la demande de la spécification
[Extensions Wasm et API DOM native](wasm-extensions-dom.md) : regarder comment Servo traite la
réentrance, les emprunts, l'enracinement face au ramasse-miettes et la pile de réactions des
éléments personnalisés, avant de figer le modèle de propriété du DOM core. Elle complète
[dom-reentrance.md](dom-reentrance.md), dont la partie 6 était écrite de mémoire.

## Ce qui a été lu

Sources de `servo/servo`, branche `main`, révision `cd0fd94` du 26 décembre 2026 :

| Fichier | Sujet |
|---|---|
| `components/script_bindings/cell.rs` | `DomRefCell` |
| `components/script_bindings/root.rs` | `Dom<T>`, `Root<T>`, `DomRoot<T>`, `RootCollection` |
| `components/script_bindings/assert.rs` | assertions de thread |
| `components/script_bindings/codegen/codegen.py` (appel des méthodes) | `[CEReactions]` |
| `components/script/dom/node/customelementregistry.rs` | pile de réactions |
| `components/script/dom/element/element.rs` (`invoke_reactions`) | file de réactions d'un élément |
| `components/script/dom/mutationobserver/mutationobserver.rs` (structure) | observateurs |
| `support/crown/src/unrooted_must_root.rs` (en-tête) | lint d'enracinement |

**Non lus** : `script_thread.rs`, la file des micro-tâches, la boucle de tâches
(`tasks/task_queue.rs`) et le détail de la remise aux observateurs de mutation. Ce que cette
note dit de la boucle d'événements de Servo se limite donc à ce que montrent les fichiers
ci-dessus.

## 1. Le modèle de propriété

Un nœud de Servo est un objet Rust dont la durée de vie appartient au ramasse-miettes de
SpiderMonkey. Trois types se partagent les rôles (`root.rs`) :

- **`Dom<T>`** : référence tracée, réservée aux champs d'autres objets du DOM. Le commentaire
  du type la dit « très dangereuse » : sur la pile, elle peut désigner de la mémoire libérée
  si une collecte survient.
- **`Root<T>` / `DomRoot<T>`** : référence enracinée, pour la pile. Elle s'inscrit à sa
  création dans une `RootCollection` et s'en retire à sa destruction ; le ramasse-miettes
  parcourt cette collection (`trace_roots`).
- **`StableTraceObject`** : trait `unsafe` qui engage l'auteur à tracer tout ce que l'objet
  possède.

Un nœud est donc atteignable par plusieurs chemins à la fois (parent, enfants, enveloppe JS,
racines sur la pile). Il ne peut pas avoir un propriétaire unique au sens de Rust, d'où le
besoin de mutabilité intérieure.

## 2. Les emprunts : `DomRefCell`

`DomRefCell<T>` enveloppe un `RefCell<T>` (`cell.rs`). Les points qui comptent pour nous :

- `borrow` et `borrow_mut` vérifient l'emprunt **à l'exécution** : un second emprunt mutable
  est un panic. Ils vérifient aussi le thread, mais par `debug_assert!` seulement
  (`assert.rs`).
- Des accès `unsafe` contournent le compteur d'emprunts pour la mise en page
  (`borrow_for_layout`, `borrow_mut_for_layout`) et pour la libération.
- **`safe_borrow_mut(&NoGC)`** lie la durée de l'emprunt à un jeton qui interdit la collecte.
  La documentation du type donne la règle : tant que l'emprunt vit, l'appelant ne tient
  qu'un `&JSContext` ; tout ce qui peut déclencher une collecte, donc tout appel de script,
  demande un `&mut JSContext`, que le compilateur refuse. L'exemple `compile_fail` du fichier
  montre exactement ce cas.

Servo a donc deux niveaux de protection contre la réentrance : un panic à l'exécution
(`RefCell`), et, là où `safe_borrow_mut` est employé, un refus à la compilation par le jeu
`&JSContext` / `&mut JSContext`. Le second est le même mécanisme que le nôtre (`host(vm)`
emprunte `&mut Vm`, `vm.call` aussi), appliqué champ par champ au lieu du document entier.

## 3. L'enracinement et le lint `crown`

La sûreté de `Dom<T>` ne tient pas au compilateur seul : Servo ajoute un lint maison,
`unrooted_must_root` (`support/crown`). Un type marqué `must_root` ne peut être ni un champ
d'une structure qui n'est pas elle-même `must_root`, ni un argument de fonction, ni une valeur
qui n'est pas liée localement.

## 4. La pile de réactions des éléments personnalisés

`CustomElementReactionStack` (`customelementregistry.rs`) suit le standard HTML à la lettre :

- `stack: DomRefCell<Vec<ElementQueue>>`, `backup_queue: ElementQueue`, et un drapeau
  « file de secours en cours de traitement ».
- **Les files contiennent des éléments, pas des réactions.** Chaque élément porte sa propre
  file de réactions (`custom_element_reaction_queue`, dans ses données rares).
  `enqueue_element` ajoute l'élément à la file du sommet de la pile, ou à la file de secours
  si la pile est vide ; dans ce cas il met en file une micro-tâche, une seule fois tant que
  le drapeau est levé.
- **`ElementQueue::invoke_reactions`** prend les éléments un par un, dans l'ordre, et appelle
  `Element::invoke_reactions`, qui vide **toute** la file de l'élément, en boucle : une
  réaction ajoutée par un rappel du même élément est exécutée avant de passer à l'élément
  suivant.
- **`pop_current_element_queue`** sort la pile entière de sa cellule (`mem::swap`) avant
  d'exécuter les réactions, puis la remet. Aucun emprunt de la pile n'est actif pendant un
  rappel : c'est la règle « muter, relâcher, mettre en file, exécuter ».
- Une réaction est une donnée : `Upgrade(définition)` ou `Callback(fonction, arguments)`. Les
  arguments d'un rappel (anciennes et nouvelles valeurs d'attribut) sont figés à la mise en
  file.
- **L'ouverture et la fermeture de la file sont générées** : `codegen.py` entoure l'appel de
  toute opération marquée `[CEReactions]` dans le Web IDL par `push_new_element_queue()` et
  `pop_current_element_queue(cx)`.

## 5. Transposable à une arène `NodeId` sans `unsafe`

| Mécanisme de Servo | Chez nous |
|---|---|
| Réactions comme données, arguments figés à la mise en file | **Repris** (`rutilium_dom::reactions::Reaction`). |
| Pile de files, file de secours, vidage au point de contrôle | **Repris** (`push_reaction_queue`, `pop_reaction_queue`, `take_backup_reactions`). |
| Sortir la file de sa cellule avant d'exécuter | **Obtenu autrement** : `pop_reaction_queue` rend la file par valeur, le document n'est plus emprunté quand la liaison exécute. |
| Refus à la compilation d'un appel de script pendant un emprunt (`&JSContext` contre `&mut JSContext`) | **Équivalent** : `&mut Vm` exclusif. Notre garantie couvre le document entier, pas un champ. |
| Ouverture de la file générée depuis `[CEReactions]` | **Transposable** : nos liaisons sont écrites à la main et ouvrent une file autour de toutes les opérations du DOM. Lire l'attribut dans `crates/rutilium-content/idl/` pour n'ouvrir que là où il le faut reste à faire. |
| Files d'éléments, une file de réactions par élément | **À reprendre** (voir 6.1). |

**Non transposable, et inutile** :

- `Dom<T>`, `Root<T>`, `RootCollection` et le lint `crown` répondent à un problème que
  l'arène n'a pas : un `NodeId` est un index, il ne peut pas désigner de la mémoire libérée,
  et les nœuds ne quittent pas l'arène. Le prix est connu : un nœud détaché et oublié n'est
  jamais rendu (issue #72 pour les enveloppes JS).
- `DomRefCell` et ses accès `unsafe` pour la mise en page : le document a un seul
  propriétaire, la mise en page le lit entre deux tâches. `unsafe` est interdit dans le
  workspace et rien ici n'en demande.
- Les assertions de thread : le document est prêté à une tâche à la fois, par `&mut`.

## 6. Recommandations

### 6.1 Files d'éléments plutôt que files de réactions (issue #68)

C'est l'écart que cette étude met au jour. `rutilium_dom::reactions` met en file des couples
(élément, réaction) et les exécute dans l'ordre de mise en file. Le standard, et Servo,
mettent en file des **éléments** et vident la file de chaque élément en entier avant de passer
au suivant. La différence se voit quand une opération touche deux éléments en alternance :

| Mises en file | Ordre du standard | Ordre actuel de Rutilium |
|---|---|---|
| A connecté, B connecté, attribut de A | A connecté, attribut de A, B connecté | A connecté, B connecté, attribut de A |

Elle se voit aussi quand un rappel de A met en file une réaction pour A pendant que B attend :
le standard l'exécute avant B. Recommandation : garder les réactions comme données, mais les
ranger par élément dans le core, la file d'une opération ne contenant que des éléments.
L'effet est à mesurer sur `custom-elements/reactions/` des Web Platform Tests ; c'est aussi la
première des questions ouvertes de `dom-reentrance.md`.

### 6.2 Lire `[CEReactions]` dans l'IDL (issue #68)

Ouvrir une file autour de toutes les opérations est correct tant que la file est vide, mais
ce n'est pas ce que dit le standard pour les opérations qui ne portent pas l'attribut : leurs
réactions doivent aller à la file de secours et attendre le point de contrôle. Servo tire la
liste de l'IDL ; nous avons les mêmes fichiers.

### 6.3 Garder la propriété unique (issue #67)

Rien dans Servo n'invite à introduire de la mutabilité intérieure dans le core. Son mécanisme
le plus récent (`safe_borrow_mut`) cherche à obtenir à la compilation ce que la propriété
unique nous donne déjà. La règle de `dom-reentrance.md` est confirmée telle quelle.

### 6.4 Une micro-tâche pour la file de secours (issue #70)

Servo traite la file de secours par une micro-tâche mise en file au premier élément, donc à
son rang parmi les autres micro-tâches. Notre point de contrôle la relève d'abord, puis vide
les micro-tâches. L'ordre diffère si une promesse est résolue avant la première réaction de
secours. Sans effet mesuré aujourd'hui ; à corriger avec 6.1.
