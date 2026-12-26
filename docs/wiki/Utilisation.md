# Utilisation

## Lancer

Depuis une copie du dépôt, sous Windows :

```bash
cargo run --release -p rutilium -- https://example.com
```

Une saisie qui n'est pas une adresse lance une recherche ; le moteur se choisit dans les
paramètres (Ctrl ,).

## Options de la ligne de commande

| Option | Effet |
|---|---|
| `ADRESSE` | ouvre l'adresse ou le fichier local dans un onglet |
| `--split ADRESSE` | ouvre l'adresse dans le second volet de la vue scindée |
| `--pin ADRESSE` | ouvre l'adresse dans un onglet épinglé |
| `--private` | fenêtre de navigation privée |
| `--profile DOSSIER` | utilise un autre dossier de profil |
| `--no-profile` | ne lit et n'écrit aucun profil |
| `--screenshot FICHIER.png` | rendu hors écran, puis sortie ; `--size 1440x900` fixe la taille, `--page-only` ne capture que la page |
| `--dump-dom` | écrit l'arbre DOM au format des tests html5lib |
| `--dom-coverage` | mesure la couverture du DOM (voir `conformance/dom.md`) |
| `--single-process` | garde tout dans le processus du navigateur |
| `--no-sandbox` | lance les processus enfants sans bac à sable, pour le diagnostic seulement |

`RUTILIUM_JOURNAL=1` écrit le journal des étapes et des scripts longs d'une page : utile pour
voir où passe le temps d'une page lente.

`about:crash` fait planter le processus de rendu de l'onglet, pour vérifier l'écran
« Cet onglet a planté ».

## Raccourcis

| Raccourci | Action |
|---|---|
| Ctrl L | saisir une adresse ou une recherche |
| Ctrl K | palette de commandes : onglets, historique, favoris, commandes |
| Ctrl F | chercher dans la page ; Entrée et Maj Entrée parcourent les occurrences |
| Ctrl V, Ctrl A | coller, tout sélectionner (pendant la saisie) |
| glisser, double clic, Ctrl A, Ctrl C | sélectionner du texte dans la page, un mot, tout ; copier |
| Maj flèches, Ctrl A, C, X, V | dans un champ d'une page : sélectionner, copier, couper, coller |
| clic droit | menu de la page : lien, copier, coller, précédent, suivant, actualiser |
| Ctrl T / Ctrl W | nouvel onglet / fermer l'onglet |
| Ctrl Maj T | rouvrir le dernier onglet fermé |
| Ctrl Maj P | épingler ou désépingler l'onglet |
| Ctrl D | ajouter la page aux favoris, ou l'en retirer |
| Ctrl H / Ctrl Maj O | ouvrir l'historique / les favoris |
| Ctrl , | ouvrir les paramètres |
| Ctrl Maj S | scinder la vue, ou la réunir |
| Ctrl Maj N | nouvelle fenêtre de navigation privée |
| Ctrl Tab | onglet suivant |
| Ctrl R, F5 | actualiser |
| Alt ← / Alt → | page précédente / suivante |

## Profil

Les onglets (épinglés, espaces, onglets fermés), l'historique, les favoris et les réglages
sont conservés dans `%LOCALAPPDATA%\Rutilium\Profil`, en fichiers texte non chiffrés. Au retour,
seul l'onglet affiché est rechargé ; les autres attendent d'être ouverts.

Limites actuelles : les cookies vivent en mémoire et sont perdus à la fermeture ; les favoris
n'ont pas de dossiers ; deux fenêtres normales sur le même profil s'écrasent l'une l'autre.
La navigation privée ne lit ni n'écrit la session et l'historique.
