# Conformité et mesures

L'objectif de Rutilium est un comportement identique à celui de Chromium. L'avancement se mesure
avec les suites publiques, pas à l'œil, et chaque rapport est versionné dans le dépôt.

## Où lire les chiffres

| Mesure | Rapport dans le dépôt |
|---|---|
| test262 (ECMAScript) | `conformance/test262.md` |
| Web Platform Tests, `dom/` | `conformance/wpt.md` |
| Web Platform Tests, `html/` | `conformance/wpt-html.md` |
| Web Platform Tests, mise en page CSS | `conformance/wpt-css.md` |
| Web Platform Tests, tests de référence (comparaison d'images) | `conformance/wpt-reference.md` |
| Web Platform Tests, transformations et animations | `conformance/wpt-animations.md` |
| Web Platform Tests, `url/` et `encoding/` | `conformance/wpt-url.md`, `conformance/wpt-encoding.md` |
| Couverture du DOM | `conformance/dom.md` |
| 50 sites courants | `conformance/sites.md` |
| Performances internes, TLS, vie privée | `docs/BANCS.md` |
| Comparaison avec les autres navigateurs (méthode ; rien n'y est encore mesuré) | `bench/comparaisons.md` |

Le README du dépôt en donne le résumé du moment.

## Comment lire ces chiffres

- **test262** : un test n'est réussi que s'il passe en mode strict et non strict. Aucun test
  n'est écarté : ceux qui demandent une fonctionnalité absente échouent.
- **Web Platform Tests** : deux taux sont publiés. Le taux en sous-tests surestime la
  conformité, car un fichier qui plante ne fait échouer aucun sous-test ; le taux en fichiers
  entièrement réussis est le plus honnête, et c'est celui que le README cite.
- **Tests de référence** : une réussite dit que le test et sa référence sont dessinés de la
  même façon, pas que le dessin est juste. Les réussites sur une page d'une seule couleur sont
  comptées à part.
- **Couverture du DOM** : elle dit qu'un membre existe, pas qu'il est conforme.
- **Sites de référence** : la page d'accueil est chargée hors écran et jugée à la main sur
  capture (lisible, partiel, vide, erreur, mur, délai). La connexion et l'action principale de
  chaque site ne sont pas encore essayées.

## Règles

- Aucun chiffre n'est estimé ni repris d'ailleurs. Un banc qui ne tourne pas est noté comme tel.
- Un taux publié ne régresse pas : une modification qui fait perdre un test réussi est
  corrigée avant d'être fusionnée.
- Une case de la feuille de route n'est cochée qu'avec sa mesure.
