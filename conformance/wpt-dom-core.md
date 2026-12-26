# Filet de conformité de la migration du DOM core

Issue #82, suivi #64. Les algorithmes du standard DOM descendent de la
liaison JavaScript vers `rutilium-dom`, pour que les pages et les extensions
WebAssembly passent par le même chemin. Les Web Platform Tests, joués à
travers le moteur JavaScript, vérifient que rien n'est perdu en route.

## Règle

Avant et après chaque lot, les dossiers `dom/`, `custom-elements/` et
`shadow-dom/` sont joués avec `--journal` ; les deux journaux sont
comparés. Aucun sous-test réussi ne doit être perdu, sinon la description
de la PR nomme chaque cas. Pour ce qui touche la boucle d'événements,
`html/webappapis/` est mesuré de la même façon.

```
cargo build -p rutilium-wpt --release
target/release/rutilium-wpt --journal avant.journal dom custom-elements shadow-dom
# … le lot …
target/release/rutilium-wpt --journal apres.journal dom custom-elements shadow-dom
diff <(grep '^PASS' avant.journal | sort) <(grep '^PASS' apres.journal | sort)
```

## Relevés

Suite `web-platform-tests/wpt` au commit `632168c` (26 décembre 2026),
58 862 sous-tests rapportés sur les trois dossiers. La suite a grandi
depuis la publication précédente de [wpt.md](wpt.md) (736 fichiers de
`dom/`, 774 aujourd'hui) : les taux de ce fichier ont baissé pour cette
raison, pas par une régression.

| Étape | PR | Sous-tests réussis | Perdus |
|---|---|---:|---:|
| Référence, avant le déplacement | | 49 549 | |
| Lots 1 à 3 : mutations de l'arbre, `Range`, attributs | #86 | 49 549 | 0 |
| Lot 4 : opérations de `Node`, `CharacterData` et `Document` | #94 | 49 549 | 0 |
| Lot 5 : accesseurs qui modifient l'arbre | #96 | 49 549 | 0 |
| Lot 7 en partie : chemin de propagation des événements | #97 | 49 549 | 0 |
| Lot 6 : pile de réactions dans le core | #100 | 49 549 | 0 |
| Liaison JavaScript branchée sur la pile de réactions | #103 | 49 733 | 3 |
| Contenu de `<template>` dans un document sans fenêtre | #105 | 49 744 | 0 (les 3 sont revenus) |
| Point de contrôle unique, tâches de l'hôte | #106 | 49 744 | 0 |
| Écouteurs et événements de l'hôte | #107 | 49 744 | 0 |
| Une seule file de tâches par page | #109 | 49 744 | 0 |
| Files d'éléments, relevé des rappels | #112 | 49 753 | 0 |
| Chaînes : chemin rapide ASCII | #113 | 49 753 | 0 |
| `isTrusted`, `element.click()` | #121 | 49 753 | 0 |

`html/webappapis/` : 732 sous-tests réussis sur 1 546, les mêmes avant et
après #109 et #121.

Détail par dossier : [wpt.md](wpt.md) pour `dom/` (46 896 sur 53 271),
[wpt-composants.md](wpt-composants.md) pour `custom-elements/` et
`shadow-dom/` (2 857 sur 5 591).

## Le même chemin depuis WebAssembly

WPT ne sait pas piloter une extension. Les tests croisés de
`crates/rutilium-content/tests/extensions.rs` (issue #84) tiennent ce rôle :
chaque scénario est joué par un script puis par une extension, et la page
doit tenir le même journal (rappels des éléments personnalisés,
`MutationObserver`, collections, `Range`, `NodeIterator`). Ils couvrent
l'insertion, le retrait, le déplacement et la pose d'attribut ; le reste
de l'interface y entrera avec les fonctions hôtes à venir.

## Limites

- Les relevés ont été pris sous Linux, pas sous Windows.
- Les dossiers de `html/` autres que `webappapis/` ne sont pas rejoués à
  chaque lot ; ils dépendent pourtant du DOM.
- Le taux en sous-tests surestime la conformité, pour la raison dite en
  tête de [wpt.md](wpt.md).
