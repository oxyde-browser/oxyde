# Contribuer à Rutilium

Merci de vouloir aider. Rutilium est un projet jeune, tenu en français : code commenté, messages
de commit, documentation et discussions.

## Avant de commencer

- La liste de tâches est [docs/FEUILLE-DE-ROUTE.md](docs/FEUILLE-DE-ROUTE.md), partie 3. Les
  cases y sont rangées dans l'ordre où les faire.
- Pour un travail de plus d'une journée, ouvrez d'abord une issue pour en parler : cela évite
  deux personnes sur la même case.
- Pour une faille de sécurité, n'ouvrez pas d'issue publique : voir [SECURITY.md](SECURITY.md).

## Mettre en place

Windows, Rust 1.90 ou plus récent, et `cargo-deny` (`cargo install cargo-deny`). Aucun
compilateur C n'est nécessaire.

```bash
cargo run -p rutilium -- tests/pages/demo.html
```

## Règles du code

- **100 % Rust** : aucune dépendance qui compile du C ou du C++. `cargo deny check` refuse les
  autres ; une nouvelle dépendance se justifie dans la PR.
- **Pas d'`unsafe`**, sauf dans `rutilium-sandbox` et `rutilium-platform`, qui appellent Win32 et où
  chaque bloc porte sa justification.
- **Ce qui vient du réseau ou d'un autre processus est hostile** : longueurs vérifiées avant
  d'allouer, pas de panique sur une entrée mal formée, récursions bornées.
- **Ce qui n'agit pas n'est pas montré** : pas de réglage ni de bouton sans effet.
- Les écarts connus d'un crate se notent dans son en-tête, sous « LIMITES CONNUES ».

## Vérifications

Avant chaque PR :

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

## Mesures

Une modification qui touche un domaine mesuré relance sa suite et joint le rapport régénéré
de `conformance/` :

| Domaine | Commande |
|---|---|
| `anatase` | `cargo run -p anatase-test262 --release -- --publier` |
| DOM, HTML | `cargo run -p rutilium-wpt --release -- --publier dom` (ou `html`, `url`, `encoding`) |
| CSS, mise en page, peinture | `cargo run -p rutilium-wpt --release -- --ref --publier css` |
| performances | `cargo run -p rutilium-bench --release -- tout --publier` |

Les suites se clonent dans `vendor/` (non versionné), comme l'explique
[conformance/README.md](conformance/README.md). Deux règles :

- **aucune suite ne régresse** : un test réussi qui échoue après la modification est corrigé
  avant la fusion (`--journal` sert à comparer deux exécutions) ;
- **aucun chiffre n'est estimé** : ce qui n'a pas été mesuré n'est pas écrit.

## Branches, commits et PR

- Une branche par sujet, nommée d'après l'étape de la feuille de route :
  `etape-i-svg`, `etape-h-websocket`.
- Des commits qui disent ce qui change, préfixés par l'étape ou le domaine :
  `Étape I : SVG — découpes (clipPath) et masques`,
  `Conformité : tests de référence 3 393 -> 3 406`.
- Une PR par branche, vers `main`. Des PR empilées se fusionnent dans l'ordre, de la base vers
  le sommet.
- La PR dit ce qui change, ce qui a été mesuré avant et après, et ce qui reste. Si une case de
  la feuille de route est faite, la PR la coche, avec sa mesure.
- Une modification visible de l'utilisateur ajoute une ligne à [CHANGELOG.md](CHANGELOG.md),
  sous « À venir ».

## Licence

En contribuant, vous acceptez que votre contribution soit distribuée sous la licence du
projet, BSD à trois clauses ([LICENSE](LICENSE)).
