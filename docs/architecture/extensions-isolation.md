# Extensions : isolation, `isTrusted` et événements simulés

Issue #78, suivi #64. Ce document fixe ce qu'une extension apprend de
l'origine d'un événement, ce que vaut `isTrusted` pour un événement
qu'elle simule, et ce que la page peut voir de l'extension.

## Ce qu'une extension apprend d'un événement

Un écouteur de l'hôte (`Page::add_event_listener`, et demain l'export
d'une extension) reçoit `HostEvent::is_trusted` :

| Origine de l'événement | `is_trusted` |
|---|---|
| Le navigateur, sur un geste de l'utilisateur (clic, touche, soumission implicite d'un formulaire) | vrai |
| Un script de la page : `dispatchEvent`, `element.click()` | faux |
| L'hôte ou une extension : `Page::dispatch_event` | faux |

La valeur est lue dans l'état interne de l'événement, que seul le moteur
écrit. Un script peut redéfinir la propriété `isTrusted` sur l'objet qu'il
tient ; l'extension n'en voit rien.

`element.click()` rendait jusqu'ici un événement de confiance, à tort :
la page pouvait fabriquer un « geste de l'utilisateur ». C'est corrigé
avec ce document.

## Décision : un événement simulé par une extension n'est pas de confiance

Pour la page comme pour les autres extensions, un événement qu'une
extension distribue a `isTrusted` faux, sans exception ni permission qui
le change.

Raisons :

- `isTrusted` veut dire « émis par le navigateur sur un geste de
  l'utilisateur ». Les pages s'en servent pour refuser les clics forgés
  (paiement, consentement). Une extension qui pourrait le poser ferait
  mentir le navigateur au nom de l'utilisateur.
- C'est le comportement des scripts de contenu des navigateurs actuels :
  un événement qu'ils distribuent est vu comme forgé.
- Les frameworks à DOM virtuel, raison d'être de la simulation, écoutent
  les événements sans regarder `isTrusted` : un `input` ou un `click`
  simulé met leur état à jour.

Conséquences à documenter pour les auteurs d'extensions :

- Une page qui filtre sur `isTrusted` ignorera l'événement simulé.
- Ce que le navigateur réserve à un geste de l'utilisateur ne sera pas
  déclenché par un événement simulé.
- Les actions par défaut d'un clic simulé (case cochée, lien suivi,
  formulaire envoyé) n'ont pas lieu aujourd'hui : voir les limites.

## Ce que la page voit de l'extension

- **Handles.** Ils vivent dans la table de l'instance (`rutilium-ext`), hors
  du tas JavaScript. Un handle d'une instance ne donne rien dans une
  autre ; tous sont refusés après une navigation.
- **Écouteurs.** Ils sont posés dans la table native des écouteurs, sans
  passer par `EventTarget.prototype.addEventListener` : une page qui
  remplace cette fonction ne les voit pas et ne peut pas les retirer.
- **Ce que la page voit quand même.** Les effets : les nœuds ajoutés, les
  attributs écrits, les événements simulés, et les enregistrements de
  ses `MutationObserver`. Une extension qui modifie le document est donc
  détectable, comme dans les autres navigateurs.
- **Ce que la page peut empêcher.** Un écouteur de la page placé avant
  celui de l'extension peut arrêter la propagation
  (`stopImmediatePropagation`). Une extension qui veut passer en premier
  écoute en capture, sur le document.

## Tests

- `host_listeners_tell_browser_events_from_forged_ones` (`rutilium-content`) :
  clic du navigateur, trois clics forgés par la page (dont un avec
  `isTrusted` redéfini), clic simulé par l'hôte, page qui espionne
  `addEventListener`.
- `a_handle_from_another_instance_gives_nothing_more` et
  `handles_do_not_survive_a_navigation` (`rutilium-ext`).

## Limites connues

- L'interface WIT des événements (issue #74) n'est pas écrite : le champ
  existe côté hôte, pas encore dans une fonction offerte au module Wasm.
- Une extension ne peut pas encore écouter ni simuler d'événement depuis
  le module Wasm ; seul l'hôte le fait. Le test « simulé par l'extension »
  passe donc par `Page::dispatch_event`, le chemin qu'elle empruntera.
- Un `click` distribué par `dispatchEvent` ou par `Page::dispatch_event`
  ne déclenche pas le comportement d'activation (la norme le demande, et
  `dom/events/Event-dispatch-click.html` échoue en partie pour cela) ;
  seul `element.click()` le fait. Une extension qui veut cocher une case
  devra passer par là tant que ce n'est pas corrigé.
- `isTrusted` est porté par le prototype d'`Event`, pas par chaque
  événement comme le veut la norme (`[LegacyUnforgeable]`) : un script
  peut donc tromper un autre script de la même page. Le test WPT
  `dom/events/Event-isTrusted.any.js` échoue pour cette raison.
- Pas de mondes isolés pour du JavaScript d'extension : les extensions
  sont en Wasm et n'ont pas d'objets JavaScript.
