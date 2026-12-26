# Extensions : modèle de capacités

Issue #76, suivi #64. Proposition : ce qu'une extension peut demander, à
quel moment c'est contrôlé, ce que l'utilisateur accepte et comment il
revient dessus. La partie « DOM » est implémentée dans `rutilium-ext` ; le
reste est décrit pour être discuté.

## Deux niveaux

Une extension n'a que ce qu'on lui a lié à l'instanciation, et sur chaque
document seulement ce que son origine autorise.

1. **Capacités**, fixées par le manifeste et acceptées à l'installation.
   Elles décident des fonctions liées à l'instance. Une capacité absente,
   ce sont des imports absents : un module qui les demande ne se charge
   pas (`Capabilities`, test `a_missing_capability_is_a_missing_import`).
   Rien à vérifier à l'exécution, rien à contourner.
2. **Droit sur le document**, décidé par l'hôte à chaque tâche d'après
   l'origine du document qu'il prête : aucun, lecture, lecture et écriture
   (`Access`, test `access_to_a_document_is_decided_at_each_call`). Une
   écriture sous un droit de lecture rend l'erreur `not-allowed` (104) et
   ne touche pas au document.

## Liste des capacités

| Capacité | Granularité | Interface WIT | État |
|---|---|---|---|
| Lire le DOM | par origine (motifs d'hôtes) | `rutilium:dom/read`, écoute de `events` | implémentée pour `document` |
| Modifier le DOM | par origine ; suppose la lecture sur les mêmes origines | `rutilium:dom/write`, émission de `events` | implémentée pour quatre fonctions |
| Réseau | par origine de destination, indépendante des origines de pages | `rutilium:net/fetch` | à concevoir |
| Stockage | un espace par extension, quota fixe ; pas d'accès au stockage des pages | `rutilium:storage/kv` | à concevoir |
| Shadow DOM fermé | tout ou rien, s'ajoute à la lecture | fonction `shadow-root` de `read`, liée à part | à concevoir |
| Pont JavaScript | par origine, s'ajoute à l'écriture | `rutilium:js/bridge` | à concevoir, voir le modèle de menace |

Motifs d'hôtes : `exemple.fr` (cet hôte), `*.exemple.fr` (ses
sous-domaines), `*` (tous). Schémas `https` et `http` seulement ; jamais
les pages internes du navigateur, ni `file:`. Pas de règle de refus dans
une première version : le droit sur une origine est le plus large de ceux
que les motifs lui donnent.

Plus strict que le Manifest V3 sur deux points : la lecture et l'écriture
sont séparées, et le réseau ne découle pas de l'accès aux pages.

## Moment du contrôle

- **À chaque tâche.** L'hôte calcule le droit d'après l'origine du
  document prêté, puis appelle l'extension. Le droit ne survit pas à
  l'appel. Sans droit sur un document, l'extension n'est pas appelée du
  tout pour lui.
- **Navigation.** Tous les handles sont refusés (`Extension::navigated`),
  et le droit est recalculé pour le nouveau document, une fois l'adresse
  finale connue : une redirection ne fait pas hériter du droit de
  l'adresse de départ.
- **Cadres.** Le droit se calcule sur l'origine du document du cadre, pas
  sur celle de la page qui le contient. Un cadre d'une autre origine est
  un autre document, avec son propre droit et ses propres handles ; avoir
  le droit sur la page ne donne rien sur lui. `about:blank` et `srcdoc`
  prennent l'origine de leur créateur.
- **Handles.** Un handle obtenu sous un droit ne vaut pas droit : chaque
  fonction revérifie. Un handle gardé d'une tâche en lecture et écriture
  ne permet pas d'écrire pendant une tâche en lecture.

## Ce que l'utilisateur voit et accepte

À l'installation, une liste en clair, une ligne par capacité demandée :
« Lire les pages de exemple.fr », « Modifier les pages de tous les
sites », « Envoyer des requêtes à api.exemple.fr ». Les demandes larges
(`*`, pont JavaScript, shadow DOM fermé) sont mises en avant. Une mise à
jour qui demande davantage est suspendue jusqu'à nouvel accord.

Révocation, depuis la page des extensions :

- **Retirer une origine ou passer en lecture seule** prend effet à la
  tâche suivante, puisque le droit est calculé à chaque appel.
  L'extension reçoit `not-allowed` et continue de fonctionner ailleurs.
- **Retirer une capacité entière** ne retire pas les imports, sans quoi
  le module ne se chargerait plus : ses fonctions restent liées et
  répondent `not-allowed`. Les imports absents sont réservés aux
  capacités que le manifeste ne demande pas.
- **Désactiver l'extension** arrête ses instances à la fin de la tâche en
  cours.

## Modèle de menace du pont JavaScript

Le pont laisse une extension lire des propriétés de la page et appeler
ses fonctions. C'est la seule capacité qui fait exécuter du code de la
page pour le compte de l'extension, et recevoir des valeurs choisies par
elle.

| Menace | Parade |
|---|---|
| La page tend un piège : accesseur, `Proxy` ou `toString` qui s'exécute pendant une lecture | Toute lecture par le pont est tenue pour un appel de code de la page : même budget, mêmes précautions ; aucune lecture « sûre » |
| La page renvoie des valeurs hostiles (chaînes énormes, objets cycliques) | Seules des valeurs copiées traversent : nombres, booléens, chaînes de taille bornée ; pas de référence d'objet JavaScript côté Wasm dans une première version |
| La page bloque l'extension (boucle sans fin dans une fonction appelée) | L'appel compte dans le budget de la tâche ; au dépassement, la tâche est abandonnée |
| Réentrance : la fonction de la page modifie le DOM pendant l'appel | Les handles restent valides ou sont refusés proprement ; l'extension ne garde aucune référence directe |
| Une extension se sert du pont pour agir avec les droits de la page (requêtes authentifiées par `fetch` de la page) | Le pont exige l'écriture sur l'origine ; l'installation le dit en clair (« agir comme vous sur ce site ») |
| La page détecte ou usurpe l'extension | Le pont n'installe rien dans la page ; les appels viennent de l'hôte |
| La page fait appeler l'extension | Aucun sens page vers extension par le pont : la page ne voit ni exports ni objets de l'extension |

Par défaut absent. À auditer avant toute mise en service.

## Limites connues

- Le manifeste (#77) n'existe pas : rien ne calcule encore le droit à
  partir de motifs et d'une origine. Les tests passent le droit à la main.
- Une seule page appelle une extension aujourd'hui, dans des tests ; les
  cadres ne sont pas branchés.
- La lecture n'offre que `document` : la séparation lecture / écriture
  est prouvée sur peu de fonctions.
- Réseau, stockage, shadow DOM fermé et pont JavaScript sont des
  propositions sans code.
