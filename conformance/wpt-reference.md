# Web Platform Tests: reference tests

Produced by `cargo run --release -p rutilium-wpt -- --ref --publier css`, on the
`web-platform-tests/wpt` suite placed in `vendor/wpt`. Each test is drawn in a
800 × 600 pixel window, then compared pixel by pixel with the page it designates
through `<link rel="match">` (or `mismatch`: they must then differ).

**Tests passed: 5696 / 11487 (49.6%)**, including 65 on a single-color page.

A pass says that the test and its reference are drawn the same way, not that the
drawing is right: two empty pages are identical. Passes "on a single-color page"
are counted separately for this reason; some are legitimate (the test expects a
blank page), others are not.

2 tests fail without having been compared: their reference is not in the local
copy of the suite.

| Directory | Tests passed | of which single-color |
|---|---:|---:|
| `css/CSS2` | 3 / 13 (23.1%) | 0 |
| `css/CSS2/abspos` | 11 / 29 (37.9%) | 0 |
| `css/CSS2/backgrounds` | 245 / 339 (72.3%) | 0 |
| `css/CSS2/bidi-text` | 21 / 105 (20.0%) | 0 |
| `css/CSS2/borders` | 363 / 506 (71.7%) | 0 |
| `css/CSS2/box` | 4 / 17 (23.5%) | 0 |
| `css/CSS2/box-display` | 83 / 120 (69.2%) | 0 |
| `css/CSS2/cascade` | 17 / 32 (53.1%) | 0 |
| `css/CSS2/cascade-import` | 5 / 8 (62.5%) | 0 |
| `css/CSS2/colors` | 10 / 19 (52.6%) | 0 |
| `css/CSS2/css1` | 69 / 164 (42.1%) | 0 |
| `css/CSS2/css21-errata` | 1 / 9 (11.1%) | 0 |
| `css/CSS2/csswg-issues/submitted/css2.1` | 1 / 3 (33.3%) | 0 |
| `css/CSS2/floats` | 54 / 136 (39.7%) | 0 |
| `css/CSS2/floats-clear` | 89 / 214 (41.6%) | 0 |
| `css/CSS2/fonts` | 136 / 160 (85.0%) | 0 |
| `css/CSS2/generated-content` | 131 / 226 (58.0%) | 0 |
| `css/CSS2/linebox` | 79 / 194 (40.7%) | 0 |
| `css/CSS2/lists` | 62 / 156 (39.7%) | 0 |
| `css/CSS2/margin-padding-clear` | 557 / 684 (81.4%) | 0 |
| `css/CSS2/media` | 14 / 17 (82.4%) | 0 |
| `css/CSS2/normal-flow` | 524 / 796 (65.8%) | 0 |
| `css/CSS2/positioning` | 321 / 520 (61.7%) | 0 |
| `css/CSS2/sec5` | 20 / 23 (87.0%) | 0 |
| `css/CSS2/selectors` | 83 / 479 (17.3%) | 1 |
| `css/CSS2/stacking-context` | 4 / 7 (57.1%) | 1 |
| `css/CSS2/syntax` | 175 / 275 (63.6%) | 0 |
| `css/CSS2/tables` | 145 / 373 (38.9%) | 0 |
| `css/CSS2/text` | 300 / 410 (73.2%) | 0 |
| `css/CSS2/ui` | 48 / 52 (92.3%) | 0 |
| `css/CSS2/values` | 9 / 25 (36.0%) | 0 |
| `css/CSS2/visudet` | 12 / 38 (31.6%) | 0 |
| `css/CSS2/visufx` | 4 / 53 (7.5%) | 0 |
| `css/CSS2/visuren` | 15 / 39 (38.5%) | 0 |
| `css/CSS2/zindex` | 15 / 31 (48.4%) | 0 |
| `css/CSS2/zorder` | 0 / 1 (0.0%) | 0 |
| `css/css-align` | 0 / 4 (0.0%) | 0 |
| `css/css-align/abspos` | 8 / 24 (33.3%) | 1 |
| `css/css-align/baseline-rules` | 2 / 8 (25.0%) | 0 |
| `css/css-align/blocks` | 7 / 35 (20.0%) | 0 |
| `css/css-align/content-distribution` | 1 / 1 (100.0%) | 0 |
| `css/css-align/content-distribution/baseline` | 1 / 14 (7.1%) | 0 |
| `css/css-align/distribution-values` | 0 / 1 (0.0%) | 0 |
| `css/css-align/gaps` | 2 / 2 (100.0%) | 0 |
| `css/css-align/self-alignment` | 0 / 9 (0.0%) | 0 |
| `css/css-animations` | 16 / 37 (43.2%) | 0 |
| `css/css-animations/parsing` | 0 / 1 (0.0%) | 0 |
| `css/css-box/margin-trim` | 1 / 43 (2.3%) | 0 |
| `css/css-display` | 37 / 91 (40.7%) | 0 |
| `css/css-display/display-visibility/tentative` | 0 / 1 (0.0%) | 0 |
| `css/css-display/invisibility` | 1 / 1 (100.0%) | 0 |
| `css/css-display/run-in` | 57 / 133 (42.9%) | 0 |
| `css/css-flexbox` | 499 / 913 (54.7%) | 8 |
| `css/css-flexbox/abspos` | 18 / 32 (56.3%) | 0 |
| `css/css-flexbox/alignment` | 5 / 8 (62.5%) | 0 |
| `css/css-flexbox/balance` | 5 / 40 (12.5%) | 0 |
| `css/css-flexbox/flex-lines` | 0 / 4 (0.0%) | 0 |
| `css/css-flexbox/intrinsic-size` | 1 / 28 (3.6%) | 0 |
| `css/css-flexbox/order` | 4 / 4 (100.0%) | 0 |
| `css/css-grid` | 41 / 62 (66.1%) | 0 |
| `css/css-grid/abspos` | 26 / 153 (17.0%) | 0 |
| `css/css-grid/alignment` | 43 / 122 (35.2%) | 0 |
| `css/css-grid/alignment/self-baseline` | 0 / 42 (0.0%) | 0 |
| `css/css-grid/animation` | 0 / 2 (0.0%) | 0 |
| `css/css-grid/grid-definition` | 18 / 42 (42.9%) | 0 |
| `css/css-grid/grid-items` | 74 / 203 (36.5%) | 0 |
| `css/css-grid/grid-lanes` | 8 / 10 (80.0%) | 0 |
| `css/css-grid/grid-lanes/abspos` | 5 / 36 (13.9%) | 0 |
| `css/css-grid/grid-lanes/alignment` | 23 / 141 (16.3%) | 1 |
| `css/css-grid/grid-lanes/animation` | 2 / 2 (100.0%) | 0 |
| `css/css-grid/grid-lanes/baseline` | 0 / 42 (0.0%) | 0 |
| `css/css-grid/grid-lanes/gap` | 0 / 6 (0.0%) | 0 |
| `css/css-grid/grid-lanes/grid-placement` | 0 / 14 (0.0%) | 0 |
| `css/css-grid/grid-lanes/intrinsic-sizing` | 4 / 69 (5.8%) | 1 |
| `css/css-grid/grid-lanes/invalidation` | 0 / 3 (0.0%) | 0 |
| `css/css-grid/grid-lanes/item-placement` | 1 / 23 (4.3%) | 1 |
| `css/css-grid/grid-lanes/item-placement/dense-packing` | 1 / 45 (2.2%) | 0 |
| `css/css-grid/grid-lanes/item-placement/fit-tolerance` | 4 / 19 (21.1%) | 3 |
| `css/css-grid/grid-lanes/item-placement/flow-tolerance` | 0 / 1 (0.0%) | 0 |
| `css/css-grid/grid-lanes/items` | 2 / 15 (13.3%) | 0 |
| `css/css-grid/grid-lanes/order` | 0 / 11 (0.0%) | 0 |
| `css/css-grid/grid-lanes/overflow` | 9 / 22 (40.9%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid-lanes` | 0 / 4 (0.0%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid-lanes/column` | 0 / 8 (0.0%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid-lanes/line-names` | 0 / 28 (0.0%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid-lanes/row` | 0 / 9 (0.0%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid-lanes/track-sizing` | 9 / 28 (32.1%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid/alignment` | 0 / 11 (0.0%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid/column` | 1 / 9 (11.1%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid/gap` | 2 / 36 (5.6%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid/row` | 1 / 7 (14.3%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid/track-sizing` | 1 / 8 (12.5%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes` | 13 / 36 (36.1%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/alignment` | 1 / 6 (16.7%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/baseline` | 11 / 18 (61.1%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/column` | 3 / 11 (27.3%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/gap` | 4 / 38 (10.5%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/line-names` | 18 / 35 (51.4%) | 7 |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/row` | 4 / 10 (40.0%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing` | 32 / 73 (43.8%) | 2 |
| `css/css-grid/grid-lanes/tentative/intrinsic-sizing` | 0 / 7 (0.0%) | 0 |
| `css/css-grid/grid-lanes/tentative/item-placement` | 0 / 38 (0.0%) | 0 |
| `css/css-grid/grid-lanes/track-sizing` | 1 / 22 (4.5%) | 0 |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat` | 6 / 40 (15.0%) | 2 |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat` | 15 / 98 (15.3%) | 3 |
| `css/css-grid/grid-model` | 27 / 57 (47.4%) | 0 |
| `css/css-grid/implicit-grids` | 3 / 3 (100.0%) | 0 |
| `css/css-grid/layout-algorithm` | 22 / 46 (47.8%) | 0 |
| `css/css-grid/placement` | 15 / 17 (88.2%) | 0 |
| `css/css-grid/subgrid` | 31 / 103 (30.1%) | 2 |
| `css/css-position` | 42 / 122 (34.4%) | 2 |
| `css/css-position/multicol` | 0 / 8 (0.0%) | 0 |
| `css/css-position/multicol/static-position` | 0 / 8 (0.0%) | 0 |
| `css/css-position/overlay` | 4 / 9 (44.4%) | 2 |
| `css/css-position/static-position` | 6 / 40 (15.0%) | 0 |
| `css/css-position/sticky` | 30 / 77 (39.0%) | 1 |
| `css/css-sizing` | 78 / 270 (28.9%) | 2 |
| `css/css-sizing/aspect-ratio` | 107 / 273 (39.2%) | 2 |
| `css/css-sizing/contain-intrinsic-size` | 2 / 28 (7.1%) | 0 |
| `css/css-sizing/responsive-iframe` | 7 / 16 (43.8%) | 0 |
| `css/css-sizing/stretch` | 0 / 31 (0.0%) | 0 |
| `css/css-tables` | 76 / 147 (51.7%) | 1 |
| `css/css-tables/height-distribution` | 1 / 12 (8.3%) | 0 |
| `css/css-tables/paint` | 2 / 6 (33.3%) | 0 |
| `css/css-tables/tentative` | 2 / 20 (10.0%) | 0 |
| `css/css-tables/tentative/paint` | 0 / 6 (0.0%) | 0 |
| `css/css-transforms` | 201 / 411 (48.9%) | 17 |
| `css/css-transforms/animation` | 14 / 27 (51.9%) | 5 |
| `css/css-transforms/document-styles` | 14 / 14 (100.0%) | 0 |
| `css/css-transforms/external-styles` | 13 / 13 (100.0%) | 0 |
| `css/css-transforms/gradientTransform` | 3 / 3 (100.0%) | 0 |
| `css/css-transforms/group` | 40 / 40 (100.0%) | 0 |
| `css/css-transforms/individual-transform` | 15 / 16 (93.8%) | 0 |
| `css/css-transforms/individual-transform/animation` | 2 / 2 (100.0%) | 0 |
| `css/css-transforms/inline-styles` | 14 / 14 (100.0%) | 0 |
| `css/css-transforms/matrix` | 69 / 69 (100.0%) | 0 |
| `css/css-transforms/patternTransform` | 2 / 2 (100.0%) | 0 |
| `css/css-transforms/rotate` | 14 / 14 (100.0%) | 0 |
| `css/css-transforms/scale` | 16 / 16 (100.0%) | 0 |
| `css/css-transforms/skewX` | 7 / 7 (100.0%) | 0 |
| `css/css-transforms/skewY` | 6 / 6 (100.0%) | 0 |
| `css/css-transforms/transform-box` | 13 / 34 (38.2%) | 0 |
| `css/css-transforms/transform-list-separation` | 11 / 11 (100.0%) | 0 |
| `css/css-transforms/transform-origin` | 81 / 81 (100.0%) | 0 |
| `css/css-transforms/translate` | 19 / 19 (100.0%) | 0 |
| `css/css-transitions` | 2 / 5 (40.0%) | 0 |
| `css/css-transitions/render-blocking` | 1 / 1 (100.0%) | 0 |
| `css/cssom-view` | 6 / 11 (54.5%) | 0 |
