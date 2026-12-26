# Extensions : modèle de thread

Issue #71 (suivi : #64). Un seul thread modifie le DOM d'une page. Reste à dire où s'exécute
l'instance Wasm d'une extension qui agit sur cette page. Cette note porte la décision ;
elle s'appuie sur ce qui existe depuis les issues #68 et #70 (file de tâches de la page,
tâches et écouteurs de l'hôte).

## 1. Décision

Validée le 26 décembre 2026.

**L'instance d'une extension s'exécute sur le thread de la page, dans le processus de rendu
de cette page, à l'intérieur d'une tâche de sa boucle d'événements.** Une instance par couple
(extension, page). Son temps est borné par un budget de carburant par tâche.

## 2. Les options

| | A. Sur le thread de la page | B. Thread isolé, appels synchrones vers le thread de la page | C. Thread ou processus isolé, messages |
|---|---|---|---|
| Latence d'un appel DOM | Un appel de fonction hôte. | Un aller-retour entre threads par appel : réveil, attente, réveil. | Pas d'appel synchrone : toute lecture devient une question et une réponse différée. |
| Atomicité d'une tâche | Acquise : la tâche tient le document du début à la fin (`ScriptEngine::run`). | À construire : le thread de la page doit rester bloqué pendant toute la tâche de l'extension, sinon JS s'intercale. | Perdue : entre deux messages, la page a pu changer. L'extension travaille sur une vue périmée. |
| Extension lente | Bloque la page. Paré par le budget (partie 3). | Bloque la page aussi, puisqu'elle doit rester bloquée pour l'atomicité. | Ne bloque pas la page. |
| Multi-processus | L'instance vit dans le processus de rendu et hérite de son bac à sable. Rien ne traverse `rutilium-ipc`. | Idem, avec un thread de plus par instance. | L'instance peut vivre ailleurs ; chaque opération traverse `rutilium-ipc`, qui copie tout (pas de mémoire partagée). |
| API DOM | Celle de la spécification : handles, lectures et écritures synchrones. | La même. | Une autre API, asynchrone, à concevoir. |
| Réentrance | Celle du document `dom-reentrance.md` : le core n'appelle jamais de code utilisateur, la tâche emprunte le document. | La même règle, plus la synchronisation entre threads. | Sans objet. |

**B n'apporte rien** : pour garder l'atomicité il doit bloquer la page comme A, et il paie en
plus un changement de thread par appel. **C change la nature du produit** : l'API DOM native et
synchrone est la raison d'être des extensions Wasm de Rutilium ; une API par messages redonnerait
le modèle des scripts de contenu qu'on a voulu quitter.

A a un seul défaut, l'extension lente, et il se traite par un budget. C'est déjà ce que fait
le moteur JavaScript pour les scripts de la page.

## 3. Budget d'une tâche d'extension

- **Mesure** : le carburant de wasmi (comptage des instructions exécutées), remis à sa valeur
  à chaque tâche. Pas d'horloge : un budget en instructions est déterministe et ne dépend pas
  de la charge de la machine. À vérifier à l'intégration de wasmi (#80) : le nom exact des
  réglages et le coût du comptage.
- **Valeur de départ** : à étalonner par #80 pour viser le même ordre de temps que le budget
  d'une tâche de script, qui est de 200 millions d'instructions du moteur JavaScript
  (`TASK_BUDGET`, `rutilium-content/src/script.rs`). Aucune valeur n'est fixée ici : il n'y a pas
  encore de runtime pour la mesurer.
- **Au dépassement** :
  1. L'appel en cours est interrompu ; la tâche de l'extension s'arrête là.
  2. Ce qu'elle a déjà modifié reste : chaque opération du core est atomique et laisse le
     document cohérent, il n'y a donc rien à défaire, et défaire demanderait un journal que
     rien d'autre ne justifie.
  3. La tâche se termine comme toute autre, par le point de contrôle des micro-tâches : les
     observateurs de la page voient les modifications faites avant l'arrêt.
  4. L'instance est tenue pour corrompue (son état interne s'est arrêté au milieu d'un
     calcul) : elle est détruite, ses handles avec elle, et recréée à la prochaine navigation
     de la page.
  5. Le dépassement est compté par extension. Au troisième sur une même page, l'extension n'y
     est plus relancée et l'interface le signale.
- **Mémoire** : une limite par instance, fixée à la création. Le dépassement se traite comme
  un dépassement de carburant.

## 4. Compatibilité

- **Boucle d'événements unique** (#70) : une tâche d'extension est une tâche de l'hôte.
  `Page::queue_task` la met dans la file de la page, à son rang ; elle se termine par le
  point de contrôle. Un écouteur d'extension est un écouteur de l'hôte
  (`Page::add_event_listener`), appelé pendant la distribution, au même rang que ceux des
  scripts. Dans les deux cas le budget s'applique à l'appel.
- **API par lots** (#75) : elle reste utile. Avec A, une traversée de frontière coûte un appel
  de fonction hôte d'un interpréteur, pas un changement de thread ; le lot sert à réduire le
  nombre de ces appels, pas à cacher une latence. Son format peut donc rester simple.
- **Handles** (#73) : un slab par instance, détruit avec elle. Comme l'instance vit dans le
  processus de la page, un handle ne traverse jamais `rutilium-ipc`.
- **Capacités** (#76) : vérifiées dans la liaison Wasm, dans le processus de rendu. Ce
  processus est celui qu'on suppose pouvoir être pris : une capacité qui protège autre chose
  que la page elle-même (réseau, stockage, autres onglets) doit être vérifiée de l'autre côté
  d'`rutilium-ipc`, par le processus du navigateur.

## 5. Ce que cette décision ne couvre pas

- **Le code d'extension qui ne tient à aucune page** (tâche de fond, état partagé entre
  onglets). Il ne peut pas vivre dans un processus de rendu. S'il existe un jour, il vivra
  dans un processus à part et parlera aux instances des pages par messages : c'est l'option C,
  mais entre deux morceaux d'une même extension, pas entre l'extension et le DOM.
- **Les cadres** : une instance par document de cadre, ou une instance qui voit les cadres de
  même origine. À trancher avec le modèle de capacités (#76).
- **Les pages sans moteur de scripts** : `Page::queue_task` y fonctionne, mais aucun événement
  n'y est distribué aujourd'hui. Une extension doit pouvoir écouter une page sans script ; la
  distribution des événements devra cesser de dépendre du moteur JavaScript.
