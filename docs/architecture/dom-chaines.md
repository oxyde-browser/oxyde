# DOM core : représentation des chaînes

Issue #66 (suivi : #64). Le DOM core sert deux clients qui ne voient pas le texte de la même
façon : JavaScript compte en unités UTF-16 (`substringData`, décalages de `Range`), une
extension Wasm parle UTF-8. Cette note fixe ce que le core stocke, ce qui se passe aux deux
frontières, et ce que coûte la conversion.

## 1. Décision

**Le core stocke de l'UTF-8 strict** : des `String` Rust, comme aujourd'hui. Ni WTF-8, ni
double représentation.

| Option | Pour | Contre | Verdict |
|---|---|---|---|
| UTF-8 strict | Aucun transcodage vers Wasm, vers l'analyseur HTML, la mise en page et le réseau, qui parlent tous UTF-8. Types standards, pas d'`unsafe`. | Un substitut isolé venu de JavaScript ne peut pas être gardé. Les décalages UTF-16 se convertissent. | **Retenu** |
| WTF-8 | Garde les substituts isolés. | Un type maison dans tout le core et chez tous ses clients ; une extension recevrait des octets qui ne sont pas de l'UTF-8 valide, à valider ou à refuser à chaque sortie. | Écarté |
| Double représentation (UTF-8 et UTF-16 côte à côte) | Décalages UTF-16 immédiats. | Mémoire doublée pour le texte, et deux copies à tenir d'accord à chaque mutation : c'est le genre d'invariant que le chemin de mutation unique cherche à éviter. | Écarté |

### Substituts isolés

Un substitut isolé (une moitié de paire UTF-16 sans l'autre) qui arrive de JavaScript est
remplacé par U+FFFD à la frontière de la liaison, avant d'entrer dans le core. C'est la règle
que le Web IDL applique aux `USVString` ; nous l'étendons aux `DOMString` qui entrent dans le
document.

- **Écart connu** : `node.data = "\uD800"` puis `node.data` rend U+FFFD, là où le standard
  rend le substitut. `dom/nodes/CharacterData-surrogates.html` des Web Platform Tests
  couvre les paires coupées ; ses six cas en échec (sur huit) le restent, c'est assumé.
- **État actuel** : le moteur JavaScript stocke lui-même ses chaînes en UTF-8 et perd déjà les
  substituts isolés (voir la feuille de route, « Chaînes UTF-16 ou à double représentation »,
  étape L). La règle ci-dessus ne change donc rien aujourd'hui ; elle dit où se fera la
  conversion le jour où le moteur gardera des unités UTF-16 : dans la liaison, jamais dans le
  core.
- Une opération du core qui coupe une paire en deux (`substringData` au milieu d'un caractère
  hors du plan de base) rend U+FFFD pour la moitié coupée. C'est déjà le comportement.

### Cohérence avec l'étape L

La ligne de l'étape L porte sur les chaînes **du moteur JavaScript**, pas sur celles du DOM.
Les deux décisions sont indépendantes : quel que soit le choix du moteur, le core reste en
UTF-8 et la liaison convertit. Si le moteur passe à l'UTF-16, chaque chaîne qui traverse la
liaison sera transcodée ; c'est un coût à mesurer à ce moment-là, avec ce banc.

## 2. Décalages

Le core garde ses décalages **en unités UTF-16** là où le standard les définit ainsi : les
opérations `CharacterData` et les bornes des plages (`Range`). C'est ce que JavaScript
attend, et les plages vivantes s'ajustent dans cette unité.

Pour Wasm, la règle est la suivante :

- Les fonctions hôtes de texte prennent et rendent des **décalages en octets UTF-8**. La
  liaison Wasm les convertit vers les unités du core.
- Un décalage qui tombe au milieu d'un caractère est une erreur (`IndexSizeError`), jamais un
  arrondi.

## 3. Coût mesuré

Banc : `cargo run -p rutilium-bench --release -- chaines` (`crates/rutilium-bench/src/chaines.rs`).
Il lit cinq unités, puis insère un caractère, dix unités avant la fin d'un nœud de texte.
Temps médian par appel, mesuré le 26 décembre 2026 dans un conteneur à 4 cœurs (Xeon à
2,3 GHz) : des ordres de grandeur, pas des chiffres de référence.

**Avant cette PR**, toute opération transcodait le texte entier :

| Texte | Caractères | `substringData` | `replaceData` | Tranche par octets |
|---|---|---|---|---|
| ASCII | 1 000 | 602 ns | 1,5 µs | 8 ns |
| ASCII | 64 000 | 42,1 µs | 84,9 µs | 8 ns |
| ASCII | 1 000 000 | 579 µs | 1,40 ms | 8 ns |
| accentué | 1 000 | 888 ns | 2,3 µs | 9 ns |
| accentué | 1 000 000 | 819 µs | 2,22 ms | 9 ns |
| hors du plan de base | 1 000 | 1,9 µs | 4,4 µs | 9 ns |
| hors du plan de base | 1 000 000 | 1,99 ms | 7,38 ms | 9 ns |

**Après**, avec un chemin rapide pour le texte ASCII (une unité UTF-16 par octet) :

| Texte | Caractères | `substringData` | `replaceData` |
|---|---|---|---|
| ASCII | 1 000 | 33 ns | 49 ns |
| ASCII | 64 000 | 842 ns | 2,3 µs |
| ASCII | 1 000 000 | 13,1 µs | 40,0 µs |
| accentué | 1 000 | 886 ns | 2,7 µs |
| accentué | 1 000 000 | 1,01 ms | 2,32 ms |
| hors du plan de base | 1 000 000 | 1,98 ms | 6,37 ms |

Ce qu'on en tire :

- Le coût est **proportionnel à la longueur du nœud**, pas à ce qu'on lit. Sur un nœud de
  1 000 caractères il reste sous 5 µs dans tous les cas ; il ne devient sensible que sur des
  nœuds de plusieurs dizaines de milliers de caractères lus en boucle.
- Le chemin ASCII divise le coût par 18 à 50 sur la lecture. Il lui reste le test
  `is_ascii`, qui parcourt le texte : 13 µs pour un million de caractères.
- Pour un texte non ASCII, convertir par parcours sans transcoder (troisième colonne du banc)
  ne gagne presque rien sur le texte accentué et environ 40 % sur les caractères hors du plan
  de base : ce n'est pas le levier.
- `replaceData` garde un coût plancher proportionnel au texte : l'ancienne valeur est copiée
  pour les observateurs de mutation.

**Si un jour la mesure le demande** (éditeur de texte, gros nœuds non ASCII), le levier est un
index par nœud : la longueur UTF-16 et un drapeau « ASCII » tenus à jour à chaque mutation,
puis des jalons tous les N caractères. Il n'est pas fait ici : rien ne le justifie encore.

## 4. Frontière Wasm

- **Entrée** (extension vers core) : la liaison lit les octets dans la mémoire de l'instance,
  les valide une fois (`str::from_utf8`) et les copie dans le core. Des octets invalides sont
  une erreur rendue à l'extension, jamais un remplacement silencieux : une extension qui
  produit de l'UTF-8 invalide a un bogue qu'elle doit voir.
- **Sortie** (core vers extension) : la liaison copie l'UTF-8 dans la mémoire de l'instance,
  sans validation, puisque le core ne contient que de l'UTF-8 valide.
- **Pas de partage de mémoire** entre le core et une instance : toute chaîne est copiée dans
  un sens ou dans l'autre. Le coût des traversées se traite par l'API par lots de la
  spécification, pas par des vues sur la mémoire du core.
