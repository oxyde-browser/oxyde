# Logos

The logos of Rutilium and of its three engines: `anatase` (JavaScript), `brookite` (CSS) and
`sagenite` (network). The files are those of the original series, unaltered. Text in them is
converted to outlines: no font is needed to display them.

For each project, in its directory:

| File | Use |
|---|---|
| `<name>-symbole.svg` | The symbol alone, on a light background. |
| `<name>-symbole-fond-sombre.svg` | The symbol alone, on a dark background. |
| `<name>-symbole-petit.svg` | The simplified symbol, for 32 px and below. |
| `<name>-symbole-monochrome.svg` | The symbol in a single color. |
| `<name>-logo.svg` | Symbol and name, on a light background. |
| `<name>-logo-fond-sombre.svg` | Symbol and name, on a dark background. |
| `<name>-mot.svg` | The name alone. |

## Where they are used

- `README.md`: `rutilium-logo.svg` and its version for dark backgrounds.
- Browser interface (title bar, welcome screen): `rutilium-symbole-petit.svg`, read at build
  time by `rutilium-ui`.
- Windows executable and window: `assets/icones/rutilium.ico` (16 to 256 px), linked into the
  binary by `crates/rutilium/build.rs`.
- Project page: `site/favicon.svg`, `site/favicon.ico` and `site/apple-touch-icon.png`.

The variants for Linux, macOS, iOS, Android, MSIX and the avatars are not in the repository:
they will enter it with the corresponding targets.

## Colors (from dark to light)

- Rutilium: `#5A0D12` `#7E1416` `#A81C1A` `#CF2A1E` `#F0452E` `#FF7354`
- Anatase: `#6B3A06` `#925208` `#BD700C` `#E0930F` `#F7B42B` `#FFD166`
- Brookite: `#1C2266` `#2A3390` `#3B49BE` `#5364E0` `#7688F5` `#A3B1FF`
- Sagenite: `#0B3F3C` `#0F5A54` `#14796F` `#1D9C8C` `#38BFA9` `#7ADFC9`
- Ink: `#160F11`
