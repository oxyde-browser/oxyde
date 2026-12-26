# Project page

The project's presentation page, served by GitHub Pages.

- `site.conf`: project name, repository, page address. It is the only place to change them.
- `index.html`, `style.css`: the page. The `{{…}}` markers are filled in when the page is built.
- `build.sh`: reads the figures from `conformance/`, the benchmark report and `Cargo.toml`, copies
  the screenshots from `docs/` and writes the page, ready to serve, with its `robots.txt` and
  `sitemap.xml`. It fails if a figure can no longer
  be found. The repository files it reads or links to are listed at its top.
- `favicon.svg`, `favicon.ico`, `apple-touch-icon.png`: the page's icons, copied from the logo set
  (see `assets/logos/`). `favicon.svg` is also the mark in the header.
- `fonts/`: Inter, Space Grotesk and JetBrains Mono from `assets/fonts/`, cut down to Latin and
  converted to WOFF2 (`pyftsubset`), with their licences.

To see the page locally:

```bash
sh site/build.sh _site
python3 -m http.server -d _site
```

The page is served at the address set in `site.conf`. It is published from the
`rutilium.github.io` repository, whose workflow checks out this repository, runs `site/build.sh`
and deploys the result; no secret is involved. Here, `.github/workflows/project-page.yml` only
checks that the page still builds.
