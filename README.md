<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logos/rutilium/rutilium-logo-fond-sombre.svg">
    <img src="assets/logos/rutilium/rutilium-logo.svg" alt="Rutilium" width="300">
  </picture>
</h1>

Un navigateur web écrit en Rust, de l'analyseur HTML au moteur JavaScript : chaque bloc de
l'architecture de Chromium (Blink, V8, cc, //net…) est réécrit en Rust, avec des bibliothèques
Rust uniquement. Cible actuelle : Windows.

![Fenêtre principale en vue scindée](docs/fenetre-principale.png)

> **Rutilium est en cours de développement et n'est pas encore un navigateur de tous les jours.**
> Beaucoup de sites réels ne s'affichent pas encore correctement, les cookies ne survivent pas
> à la fermeture et le bac à sable n'est pas terminé. Ne l'utilisez pas pour des données
> sensibles. Voir [Où en est Rutilium](#où-en-est-rutilium) et [Avertissements](#avertissements).

## Ce qui le distingue

- **100 % Rust** : aucune dépendance C ou C++ compilée. Seules exceptions, les API du système
  appelées par `windows-rs` / `windows-sys`. `cargo deny check` fait respecter la règle
  ([deny.toml](deny.toml)) pour la cible Windows.
- **`unsafe` interdit** dans 19 crates sur 21 (`unsafe_code = "forbid"`). Les deux exceptions,
  `rutilium-sandbox` et `rutilium-platform`, appellent Win32 et justifient chaque bloc.
- **Un moteur JavaScript maison**, `anatase` : analyseur, bytecode à registres, interpréteur,
  ramasse-miettes, modules, expressions rationnelles, `Temporal`.
- **Un processus de rendu par onglet**, voué à un site, lancé dans un bac à sable Windows ;
  un processus réseau à part.
- **Des chiffres mesurés, jamais estimés** : l'avancement se lit dans les suites publiques
  (test262, Web Platform Tests), pas à l'œil. Un banc qui ne tourne pas est noté comme tel.

## Où en est Rutilium

Mesures publiées dans le dépôt, à la date de chaque rapport :

| Mesure | Résultat | Détail |
|---|---|---|
| test262 (conformité ECMAScript) | 48 357 tests réussis sur 48 795 (99,1 %) | [conformance/test262.md](conformance/test262.md) |
| Web Platform Tests, `dom/` | 533 fichiers entièrement réussis sur 736 (72,4 %) | [conformance/wpt.md](conformance/wpt.md) |
| Web Platform Tests, `html/` | 2 398 fichiers sur 7 308 (32,8 %) | [conformance/wpt-html.md](conformance/wpt-html.md) |
| Web Platform Tests, mise en page CSS | 587 fichiers sur 2 269 (25,9 %) | [conformance/wpt-css.md](conformance/wpt-css.md) |
| Web Platform Tests, tests de référence de `css/` (comparaison d'images) | 3 485 tests sur 7 210 (48,3 %) | [conformance/wpt-reference.md](conformance/wpt-reference.md) |
| Web Platform Tests, transformations, transitions, animations | 70 fichiers sur 363 (19,3 %) | [conformance/wpt-animations.md](conformance/wpt-animations.md) |
| Web Platform Tests, `url/` | 16 fichiers sur 34 (47,1 %) | [conformance/wpt-url.md](conformance/wpt-url.md) |
| Web Platform Tests, `encoding/` | 44 fichiers sur 153 (28,8 %) | [conformance/wpt-encoding.md](conformance/wpt-encoding.md) |
| Couverture du DOM (membres des interfaces décrites par l'IDL de Rutilium) | 329 sur 342 (96,2 %) | [conformance/dom.md](conformance/dom.md) |
| 50 sites courants, page d'accueil jugée sur capture | 19 lisibles, 13 partielles (15 novembre 2026) | [conformance/sites.md](conformance/sites.md) |
| TLS face à badssl.com | 18 contrôles conformes sur 19 au dernier rapport ; la révocation, seul échec, est corrigée depuis et le rapport reste à régénérer | [docs/BANCS.md](docs/BANCS.md) |
| En-têtes envoyés (vie privée) | 7 contrôles conformes sur 8 au dernier rapport ; `Sec-GPC`, seul échec, est envoyé depuis et le rapport reste à régénérer | [docs/BANCS.md](docs/BANCS.md) |

Pour les Web Platform Tests, le taux compte les fichiers dont tous les sous-tests passent :
c'est le plus sévère des deux taux publiés. Rutilium ne termine encore aucun des bancs de
performance publics (Speedometer, JetStream, MotionMark) ; la méthode de comparaison prévue
est dans [bench/comparaisons.md](bench/comparaisons.md).

Ce qui marche aujourd'hui, en bref :

- **Pages** : HTML, CSS, mise en page (blocs, flex, grille, tableaux, flottants,
  positionnement), SVG, images PNG / JPEG / WebP / GIF, formulaires, cadres, scripts classiques
  et modules, `fetch` et `XMLHttpRequest`. La fidélité se mesure aux taux ci-dessus.
- **Navigateur** : onglets, onglets épinglés, espaces, vue scindée, onglets verticaux ou
  horizontaux, historique, favoris, paramètres, palette de commandes, recherche dans la page,
  navigation privée, reprise de la session, écran « Cet onglet a planté ».
- **Réseau** : HTTP/1.1, HTTP/2, TLS, cookies en mémoire.

Ce qui manque, et dans quel ordre le faire : [docs/FEUILLE-DE-ROUTE.md](docs/FEUILLE-DE-ROUTE.md),
partie 3. Trois paliers y sont définis (alpha, bêta, 1.0) ; l'alpha n'est pas encore atteint.

## Essayer

Il faut Windows et Rust 1.90 ou plus récent. Depuis une copie du dépôt :

```bash
cargo run --release -p rutilium -- https://example.com
```

Vue scindée et onglet épinglé :

```bash
cargo run -p rutilium -- tests/pages/demo.html --split https://example.com --pin https://docs.rs
```

Rendu hors écran (capture de la fenêtre, ou de la page seule avec `--page-only`) :

```bash
cargo run -p rutilium -- --screenshot capture.png --size 1440x900 tests/pages/demo.html
```

Les raccourcis clavier, les autres options de la ligne de commande et le profil sont décrits
dans le wiki : [Utilisation](docs/wiki/Utilisation.md). Les versions publiées, quand il y en
a, sont dans l'onglet [Releases](../../releases) ; leurs notes sont dans
[CHANGELOG.md](CHANGELOG.md).

| | |
|---|---|
| ![Nouvel onglet](docs/nouvel-onglet.png) | ![Page scriptée](docs/page-scriptee.png) |

## Architecture

Un crate par bloc de Chromium. La chaîne de rendu d'une page :

```
octets ─ sagenite ─▶ rutilium-html ─▶ rutilium-dom ─▶ brookite ─▶ rutilium-layout ─▶ rutilium-paint ─▶ rutilium-gpu
         (//net)      (analyseur)   (arbre)      (cascade)    (LayoutNG)      (liste          (Vello, wgpu,
                                                               + rutilium-text    d'affichage)    Direct3D 12)
                                                                 (Parley)
```

| Crate | Rôle | Équivalent Chromium |
|---|---|---|
| `rutilium` | exécutable : fenêtre, onglets, espaces, chargements, accessibilité | `chrome/` |
| `rutilium-ui` | interface du navigateur | Views |
| `rutilium-content` | page : du HTML à la liste d'affichage, images, DOM exposé aux scripts | `content/renderer` |
| `sagenite` | HTTP/1.1, HTTP/2, TLS, cookies | `//net`, BoringSSL |
| `rutilium-html` | tokenizer et construction d'arbre WHATWG | analyseur HTML de Blink |
| `rutilium-dom` | arbre de nœuds en arène | DOM de Blink |
| `brookite` | syntaxe, sélecteurs, cascade | moteur de style de Blink |
| `rutilium-layout` | mise en page | LayoutNG |
| `rutilium-text` | polices, mise en forme, coupure de lignes (Parley, HarfRust, ICU4X) | HarfBuzz, ICU |
| `rutilium-paint` | liste d'affichage | paint de Blink |
| `rutilium-gpu` | rastérisation (Vello sur wgpu) | Skia, Dawn |
| `rutilium-compositor` | arbre de défilement, composition | cc, Viz |
| `anatase` | moteur JavaScript | V8 (Ignition, Irregexp) |
| `rutilium-bindings` | générateur de liaisons Web IDL | bindings de Blink |
| `rutilium-ipc` | messages typés entre processus | Mojo |
| `rutilium-sandbox` | bac à sable Windows des processus de rendu et réseau | `//sandbox/win` |
| `rutilium-storage` | profil sur disque : session, historique, favoris, réglages | `//components/sessions`, `history`, `bookmarks`, `prefs` |
| `rutilium-platform` | abstraction du système | `//ui/base`, `//base` |
| `anatase-test262` | lanceur de la suite test262 | `test262` de V8 |
| `rutilium-wpt` | lanceur des Web Platform Tests | `wptrunner` |
| `rutilium-bench` | bancs d'essai et rapport publié | Telemetry |

Plus de détail : [Architecture](docs/wiki/Architecture.md) dans le wiki, et l'en-tête de chaque
crate (« LIMITES CONNUES »).

## Avertissements

- **Bac à sable incomplet** : les processus de rendu tournent avec un jeton restreint, une
  intégrité basse et un objet de travail, mais pas encore dans un `AppContainer` ; les cadres
  d'un autre site vivent dans le processus de leur page ; il n'y a pas de processus GPU.
- **TLS** : le fournisseur cryptographique `rustls-rustcrypto` est une préversion non auditée,
  retenue pour rester en Rust pur. La révocation est contrôlée par liste de révocation (CRL)
  pour le certificat du serveur seulement, pas pour ses intermédiaires, et en échec doux : si
  la liste est introuvable, trop lente ou illisible, la connexion est acceptée.
- **Rien n'est chiffré sur disque** : le profil (session, historique, favoris, réglages) est
  fait de fichiers texte dans `%LOCALAPPDATA%\Rutilium\Profil`. Deux fenêtres sur le même profil
  s'écrasent l'une l'autre. Les cookies restent en mémoire et sont perdus à la fermeture.
- **Pas de mises à jour automatiques** : une préversion ne se corrige pas toute seule.
- **Processeur au repos avec un pilote AMD** : sur Radeon (pilote 26.10.1), un fil interne du
  pilote graphique occupe un cœur en permanence après quelques images présentées ; cause non
  élucidée.

Pour signaler une faille : [SECURITY.md](SECURITY.md).

## Contribuer

Les vérifications à passer avant toute PR :

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

La méthode de travail (branches, mesures, règles) est dans [CONTRIBUTING.md](CONTRIBUTING.md).
Les bancs d'essai se relancent avec `cargo run -p rutilium-bench --release -- tout --publier`
([docs/BANCS.md](docs/BANCS.md)) ; les suites de conformité, comme indiqué dans
[conformance/README.md](conformance/README.md).

## Licences

Rutilium est distribué sous licence BSD à trois clauses ([LICENSE](LICENSE)).

Les polices Inter, Space Grotesk et JetBrains Mono, embarquées dans l'exécutable depuis
`assets/fonts/`, proviennent du dépôt `google/fonts` et sont distribuées sous licence SIL Open
Font License 1.1 (texte dans chaque dossier, `OFL.txt`).
