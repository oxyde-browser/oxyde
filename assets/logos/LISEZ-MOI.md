# Logos

Les logos de Rutilium et de ses trois moteurs : `anatase` (JavaScript), `brookite` (CSS) et
`sagenite` (réseau). Les fichiers sont ceux de la série d'origine, sans retouche. Les textes y sont
vectorisés : aucune police n'est nécessaire pour les afficher.

Pour chaque projet, dans son dossier :

| Fichier | Usage |
|---|---|
| `<nom>-symbole.svg` | Le symbole seul, sur fond clair. |
| `<nom>-symbole-fond-sombre.svg` | Le symbole seul, sur fond sombre. |
| `<nom>-symbole-petit.svg` | Le symbole simplifié, pour 32 px et moins. |
| `<nom>-symbole-monochrome.svg` | Le symbole en une seule couleur. |
| `<nom>-logo.svg` | Symbole et nom, sur fond clair. |
| `<nom>-logo-fond-sombre.svg` | Symbole et nom, sur fond sombre. |
| `<nom>-mot.svg` | Le nom seul. |

## Où ils servent

- `README.md` : `rutilium-logo.svg` et sa version pour fond sombre.
- Interface du navigateur (barre de titre, écran de bienvenue) : `rutilium-symbole-petit.svg`, lu à
  la compilation par `rutilium-ui`.
- Exécutable et fenêtre Windows : `assets/icones/rutilium.ico` (16 à 256 px), lié dans le binaire
  par `crates/rutilium/build.rs`.
- Page projet : `site/favicon.svg`, `site/favicon.ico` et `site/apple-touch-icon.png`.

Les déclinaisons pour Linux, macOS, iOS, Android, MSIX et les avatars ne sont pas dans le dépôt :
elles y entreront avec les cibles correspondantes.

## Couleurs (du sombre au clair)

- Rutilium : `#5A0D12` `#7E1416` `#A81C1A` `#CF2A1E` `#F0452E` `#FF7354`
- Anatase : `#6B3A06` `#925208` `#BD700C` `#E0930F` `#F7B42B` `#FFD166`
- Brookite : `#1C2266` `#2A3390` `#3B49BE` `#5364E0` `#7688F5` `#A3B1FF`
- Sagenite : `#0B3F3C` `#0F5A54` `#14796F` `#1D9C8C` `#38BFA9` `#7ADFC9`
- Encre : `#160F11`
