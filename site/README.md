# Page projet

La page de présentation du projet, servie par GitHub Pages.

- `site.conf` : nom du projet, dépôt, adresse de la page. C'est le seul endroit où les changer.
- `index.html`, `style.css` : la page. Les repères `{{…}}` sont remplis à l'assemblage.
- `assembler.sh` : lit les chiffres dans `conformance/`, `docs/BANCS.md` et `Cargo.toml`, copie les
  captures de `docs/` et écrit la page prête à servir. Il échoue si un chiffre n'est plus trouvé.
- `favicon.svg`, `favicon.ico`, `apple-touch-icon.png` : icônes de la page, copiées de la série de logos
  (voir `assets/logos/LISEZ-MOI.md`). `favicon.svg` sert aussi de symbole dans l'en-tête.
- `polices/` : Inter, Space Grotesk et JetBrains Mono de `assets/fonts/`, réduites au latin et
  converties en WOFF2 (`pyftsubset`), avec leurs licences.

Voir la page en local :

```bash
sh site/assembler.sh _site
python3 -m http.server -d _site
```

La mise en ligne se lance à la main : voir `.github/workflows/page-projet.yml`.
