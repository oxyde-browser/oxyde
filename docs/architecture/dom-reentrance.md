# DOM core : propriété de l'arbre et réentrance

Conception de l'issue [#67](https://github.com/rutilium/oxyde/issues/67). Elle complète
[`dom-core-mutations.md`](dom-core-mutations.md) (le seul chemin de mutation, issue #65) et
prépare les issues #68 (réactions des éléments personnalisés), #70 (boucle d'événements
commune) et #73 (liaison Wasm).

Le problème : une mutation peut déclencher du code de la page ou d'une extension
(`connectedCallback`, écouteur, observateur, script inséré), et ce code modifie à son tour le
DOM. Il faut que l'arbre soit toujours dans un état cohérent quand ce code s'exécute, et que
rien ne tienne un accès à l'arbre pendant ce temps.

## 1. Qui possède le document

- **L'arbre appartient à la page.** `rutilium-content` possède un `Document` par page : une arène
  (`Vec<Node>`) sans `Rc<RefCell<_>>`. Tous les documents d'une page (cadres, documents créés
  par script) vivent dans cette même arène.
- **Il est prêté à une tâche.** Pour la durée d'une tâche de script, la page prête son
  `Document` à l'hôte de la machine (`ScriptEngine::run` : échange à l'entrée, échange à la
  sortie). Hors d'une tâche, la mise en page et le dessin le lisent sans concurrence.
- **Un seul fil le modifie**, et seulement pendant une tâche de la boucle d'événements (#70).

Ce modèle ne change pas. Il s'étend aux extensions ainsi : une tâche d'extension reçoit le
même prêt, par le même chemin, et le rend à la fin de la tâche. Il n'y a jamais deux prêts à la
fois, donc jamais de moteur JavaScript et d'instance Wasm qui tiennent l'arbre en même temps.

## 2. Comment le code y accède

| Appelant | Accès | Peut appeler du code utilisateur ? |
|---|---|---|
| `rutilium-dom` (le core) | `&mut Document` reçu en argument | **Non, jamais** |
| Liaison JavaScript | `host(vm)` : l'hôte est rangé dans la machine, il faut `&mut Vm` pour l'atteindre | Oui, par `vm.call`, qui demande aussi `&mut Vm` |
| Liaison Wasm (#73) | L'état hôte de l'instance, atteint par le contexte de l'appel | Oui, en rendant la main à l'instance |
| Analyseur HTML, éditeur | `&mut Document` | Non : ils rendent la liste de ce qu'il faut exécuter |

## 3. La règle

> **Aucun accès au document ne traverse un appel vers du code utilisateur.**
> Muter, relâcher, mettre en file, exécuter.

Elle tient par trois moyens, tous vérifiables.

### 3.1 Le core ne peut pas appeler de code utilisateur

`rutilium-dom` ne dépend d'aucun moteur (ni `anatase`, ni runtime Wasm) et ne garde aucune
fermeture. Une fonction du core ne peut donc qu'aller au bout de son algorithme : elle n'est
jamais interrompue au milieu, et l'arbre est cohérent à chacun de ses retours.

Ce que le standard fait « pendant » un algorithme (exécuter un script inséré, appeler un
rappel) devient chez nous une **donnée rendue par le core** : la liste des scripts reliés, les
réactions mises en file (#68), les enregistrements de mutation. La liaison les exécute après
le retour du core.

*Vérification* : un test d'`rutilium-dom` lit son propre `Cargo.toml` et échoue si le crate
gagne une dépendance. Ajouter une dépendance au core devient un choix visible en relecture.

### 3.2 Côté JavaScript, le compilateur refuse l'emprunt

Le document est dans l'hôte, et l'hôte est dans la machine : `host(vm)` emprunte `vm` en
exclusivité. Appeler du code de la page (`vm.call`, `vm.to_string`, `vm.get` sur un objet de
la page) demande aussi `&mut Vm`. Tenir `&mut h.doc` ou `&h.doc` par-dessus un tel appel est
donc une erreur de compilation, pas une convention.

Conséquence à garder : **le document ne doit jamais sortir de l'hôte** sous une forme qui
échappe à cet emprunt (`Rc<RefCell<Document>>`, pointeur brut, copie de travail). C'est
l'équivalent, obtenu par la propriété, de ce que Servo obtient par des vérifications à
l'exécution (voir la partie 6).

### 3.3 Côté Wasm, la même forme est exigée

L'issue #73 doit ranger le prêt du document dans l'état hôte de l'instance, de sorte qu'une
fonction hôte ne puisse pas rendre la main à l'instance en gardant une référence dans l'arbre.
Les poignées (`u32` + génération) sont le seul lien qu'une extension garde d'un appel à
l'autre. C'est un critère d'acceptation à ajouter à #73.

### 3.4 Ce que les types ne voient pas : les copies périmées

L'emprunt est relâché, mais une liaison peut garder une **valeur** lue avant l'appel
utilisateur : un `NodeId`, un rang d'attribut, une longueur. Après l'appel, elle peut être
fausse. Règle de relecture pour toute fonction de liaison qui appelle du code utilisateur :

1. convertir tous les arguments d'abord (`to_string` peut exécuter un `toString` de la page) ;
2. appeler le core une fois, pour toute la mutation ;
3. exécuter ensuite ce que le core a rendu, sans rien supposer de l'arbre : relire ce dont on
   a besoin.

Un `NodeId` reste toujours valide (un nœud n'est jamais retiré de l'arène) ; ce qui peut
changer, c'est sa place dans l'arbre.

## 4. Où le code utilisateur s'exécute

| Point | Quand | Aujourd'hui | Cible |
|---|---|---|---|
| Conversion d'arguments (`toString`, `valueOf`, accesseurs d'un dictionnaire d'options) | Avant la mutation | Liaison, avant l'appel au core | Inchangé |
| Script classique inséré | Juste après l'insertion qui le relie au document | `scripts::run_inserted`, après le retour du core | Inchangé |
| Réactions des éléments personnalisés | À la sortie de l'opération `[CEReactions]` la plus extérieure ; file de secours au point de contrôle des micro-tâches | `components.js` : `attributeChangedCallback` pendant l'appel, les autres par un observateur en fin de tâche | Pile de réactions dans le core, vidée par la liaison (#68) |
| Écouteurs d'événements | Pendant `dispatchEvent` et la distribution des événements du navigateur | `events.rs` ; le chemin vient du core (`event_path`) | Registre des écouteurs commun à JS et Wasm (#70, lot 7) |
| Filtre de `NodeIterator` / `TreeWalker` | Pendant `nextNode()` et ses pareils | `traversal.js`, avec le drapeau « actif » du standard | Inchangé |
| Rappels de `MutationObserver` | Point de contrôle des micro-tâches | `mutation.rs` : journal du core relevé, rappels appelés par tours bornés | Inchangé pour JS ; même relevé pour Wasm (#70) |
| Micro-tâches, minuteurs, promesses | Entre les tâches ou à leur fin | Boucle d'`rutilium-content` | Boucle commune (#70) |

Tous ces points sont dans une liaison ou dans la boucle. Aucun n'est dans le core.

## 5. Cas de réentrance

Pour chacun : ce que le standard demande, et ce qui le garantit ici. Les cas marqués *(#68)*
ne seront conformes qu'avec la pile de réactions ; ils décrivent la cible.

| Cas | Comportement attendu | Garantie |
|---|---|---|
| Un script inséré modifie l'arbre, ou se retire lui-même | L'insertion est terminée avant qu'il s'exécute. Un script du même lot qui n'est plus relié au document quand vient son tour ne s'exécute pas. | Le core rend la main avant ; `run_inserted` revérifie le lien au document pour chaque script |
| `appendChild` dans un `connectedCallback` *(#68)* | L'insertion extérieure est complète. L'appel intérieur ouvre sa propre file de réactions, vidée avant qu'il ne rende la main : les réactions s'exécutent en profondeur d'abord. | Une file par opération `[CEReactions]`, empilée dans le core ; la liaison vide celle du sommet |
| `setAttribute` dans un `attributeChangedCallback` *(#68)* | Même règle : le rappel intérieur part avant le retour du `setAttribute` intérieur. Les anciennes et nouvelles valeurs sont celles du moment de la mutation, pas du moment de l'appel. | La réaction porte ses valeurs comme données, figées par le core à la mutation |
| Un rappel retire un élément dont une réaction attend dans la même file *(#68)* | La réaction déjà en file s'exécute quand même ; le retrait a mis en file sa propre réaction, qui s'exécute après. | Les files sont des données du core, pas des parcours de l'arbre |
| Un écouteur retire la cible, ou un ancêtre, pendant la distribution | Le chemin est calculé une fois, avant le premier écouteur. Les écouteurs restants du chemin sont appelés. | `event_path` est appelé avant toute invocation |
| Un écouteur ajoute ou retire un écouteur sur la cible en cours | L'ajout ne vaut pas pour cet événement ; un écouteur retiré avant son tour n'est pas appelé. | La liste est copiée avant les appels ; le retrait doit être revérifié avant chaque appel (à contrôler au lot 7) |
| Un écouteur distribue un autre événement (`dispatchEvent` imbriqué) | La distribution intérieure se fait entièrement, puis l'extérieure reprend. Redistribuer l'événement en cours lève `InvalidStateError`. | L'état de distribution est porté par l'objet événement |
| Un rappel de `MutationObserver` modifie le document | Les nouvelles mutations font de nouveaux enregistrements, remis à un tour suivant, jamais pendant le rappel en cours. | Journal du core relevé au début de chaque tour ; tours bornés (`MAX_ROUNDS`) |
| Le filtre d'un `NodeIterator` rappelle `nextNode()` sur le même itérateur | `InvalidStateError`. | Drapeau « actif » de `traversal.js` |
| Le filtre d'un `NodeIterator` retire le nœud de référence | L'itérateur est ajusté au retrait (« pre-removing steps »). | Le core ajuste plages et itérateurs à chaque retrait |
| Une mutation pendant un algorithme de `Range` (`extractContents`…) | Impossible : l'algorithme ne rend pas la main. | Tout l'algorithme est dans le core |
| Une extension modifie le DOM pendant une tâche de la page | Impossible : une tâche Wasm est une tâche. | Un seul prêt du document à la fois (partie 1, #70) |

Chaque ligne doit avoir un test avant la fermeture de l'issue #84 (tests de réentrance et de
cohérence croisée) ; plusieurs sont déjà couvertes par les Web Platform Tests de
`custom-elements/reactions/` et `dom/events/`.

## 6. Ce que l'on retient de Servo

L'étude complète est dans [etude-servo-script.md](etude-servo-script.md) (issue #69), faite sur
les sources. Elle confirme les points ci-dessous et ajoute un écart à corriger : le standard
et Servo mettent en file des éléments, chacun avec sa file de réactions, là où notre première
version met en file des couples (élément, réaction).

- **Servo met chaque nœud derrière des cellules à emprunt vérifié à l'exécution**
  (`DomRefCell`) parce que ses nœuds sont des objets gérés par le ramasse-miettes de
  SpiderMonkey, atteignables par plusieurs chemins. Une réentrance mal placée y est un panic.
  Rutilium n'a pas ce risque sous cette forme : l'arène a un seul propriétaire et l'emprunt est
  vérifié à la compilation (3.2). C'est l'avantage à ne pas perdre.
- **Servo marque dans les signatures les fonctions qui peuvent exécuter du script** : elles
  prennent `&mut JSContext`, et un emprunt pris par `safe_borrow_mut` retient un `&JSContext`
  qui les rend inappelables tant qu'il vit. Nous obtenons le même marquage : une fonction qui
  peut exécuter du code utilisateur prend `&mut Vm` ; une fonction qui prend `&mut Document`
  ne le peut pas.
- **La pile de réactions des éléments personnalisés de Servo suit le standard HTML** : une
  pile de files d'éléments, poussée à l'entrée d'une opération `[CEReactions]` et vidée à sa
  sortie, plus une file de secours vidée au point de contrôle des micro-tâches. Nous
  reprenons cette forme (partie 7), avec les réactions comme données du core.
- **Les liaisons de Servo sont générées depuis le Web IDL**, y compris l'ouverture et la
  fermeture de la file `[CEReactions]`. Les nôtres sont écrites à la main : l'attribut
  `[CEReactions]` des fichiers `crates/rutilium-content/idl/` doit donc servir de liste de
  contrôle pour savoir quelles méthodes ouvrent une file.

## 7. Ce qui en découle pour #68 et #70

**Pile de réactions (#68).** Le core tient :

- l'état de chaque élément personnalisé (indéfini, à promouvoir, personnalisé, en échec), un
  identifiant opaque de sa définition et les noms d'attributs qu'elle observe ;
- une pile de files. Une réaction est une donnée : `Connected`, `Disconnected`,
  `Adopted { ancien, nouveau }`, `AttributeChanged { nom, ancienne, nouvelle, espace }`,
  `Upgrade` ;
- les mutations du core (`insert`, `remove`, `set_attribute`, adoption) mettent les réactions
  en file elles-mêmes, pour tout appelant.

La liaison entoure chaque opération `[CEReactions]` : elle pousse une file, appelle le core,
dépile la file et exécute ses réactions avec le moteur. Sans file ouverte (analyseur, éditeur),
les réactions vont dans la file de secours, vidée au point de contrôle des micro-tâches.
`components.js` ne garde que les définitions (`customElements.define`) et les constructeurs.

**Boucle commune (#70).** Une tâche, qu'elle vienne de JavaScript ou d'une extension, suit la
même séquence : prêt du document, exécution, point de contrôle des micro-tâches (file de
secours des réactions, puis remise aux observateurs de mutation, par tours bornés), retour du
document. Les enregistrements de mutation sont relevés dans le journal du core, donc une
mutation d'extension est vue par les observateurs de la page à la fin de la tâche de
l'extension.

**Écouteurs (lot 7).** Le registre des écouteurs devient commun : une entrée désigne sa cible
et un rappel opaque (fonction JavaScript ou export d'une instance Wasm). La distribution reste
dans la boucle, hors du core, puisqu'elle appelle du code utilisateur ; le core fournit le
chemin (`event_path`).

## Questions ouvertes

- Ordre exact des réactions quand un rappel déplace un élément déjà en file : à fixer contre
  les Web Platform Tests de `custom-elements/reactions/` pendant #68, pas ici.
- Une extension peut-elle recevoir des réactions d'éléments personnalisés qu'elle définit
  elle-même ? Rien dans la spécification du projet ne le demande ; hors périmètre tant que le
  modèle de capacités (#76) ne le prévoit pas.
