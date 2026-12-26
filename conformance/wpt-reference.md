# Web Platform Tests: reference tests

Produced by `cargo run --release -p rutilium-wpt -- --ref --publier css`, on the
`web-platform-tests/wpt` suite placed in `vendor/wpt`. Each test is drawn in a
800 × 600 pixel window, then compared pixel by pixel with the page it designates
through `<link rel="match">` (or `mismatch`: they must then differ).

**Tests passed: 3485 / 7210 (48.3%)**, including 81 on a single-color page.

A pass says that the test and its reference are drawn the same way, not that the
drawing is right: two empty pages are identical. Passes "on a single-color page"
are counted separately for this reason; some are legitimate (the test expects a
blank page), others are not.

7 tests fail without having been compared: their reference is not in the local
copy of the suite.

| Directory | Tests passed | of which single-color |
|---|---:|---:|
| `css/CSS2` | 8 / 13 (61.5%) | 0 |
| `css/CSS2/box-display` | 81 / 120 (67.5%) | 0 |
| `css/CSS2/floats` | 47 / 125 (37.6%) | 0 |
| `css/CSS2/margin-padding-clear` | 557 / 684 (81.4%) | 0 |
| `css/CSS2/normal-flow` | 474 / 793 (59.8%) | 0 |
| `css/CSS2/positioning` | 329 / 520 (63.3%) | 0 |
| `css/css-align` | 0 / 3 (0.0%) | 0 |
| `css/css-align/abspos` | 6 / 19 (31.6%) | 0 |
| `css/css-align/baseline-rules` | 2 / 8 (25.0%) | 0 |
| `css/css-align/blocks` | 6 / 21 (28.6%) | 0 |
| `css/css-align/content-distribution` | 1 / 1 (100.0%) | 0 |
| `css/css-align/distribution-values` | 0 / 1 (0.0%) | 0 |
| `css/css-align/gaps` | 2 / 2 (100.0%) | 0 |
| `css/css-align/self-alignment` | 0 / 9 (0.0%) | 0 |
| `css/css-animations` | 15 / 35 (42.9%) | 3 |
| `css/css-animations/parsing` | 0 / 1 (0.0%) | 0 |
| `css/css-box/margin-trim` | 1 / 42 (2.4%) | 0 |
| `css/css-display` | 35 / 90 (38.9%) | 0 |
| `css/css-display/run-in` | 53 / 133 (39.8%) | 0 |
| `css/css-flexbox` | 475 / 908 (52.3%) | 8 |
| `css/css-flexbox/abspos` | 18 / 32 (56.3%) | 0 |
| `css/css-flexbox/alignment` | 5 / 8 (62.5%) | 0 |
| `css/css-flexbox/balance` | 5 / 40 (12.5%) | 0 |
| `css/css-flexbox/flex-lines` | 0 / 4 (0.0%) | 0 |
| `css/css-flexbox/intrinsic-size` | 1 / 28 (3.6%) | 0 |
| `css/css-flexbox/order` | 4 / 4 (100.0%) | 0 |
| `css/css-grid` | 35 / 58 (60.3%) | 0 |
| `css/css-grid/abspos` | 26 / 153 (17.0%) | 0 |
| `css/css-grid/alignment` | 38 / 125 (30.4%) | 0 |
| `css/css-grid/alignment/self-baseline` | 0 / 42 (0.0%) | 0 |
| `css/css-grid/animation` | 0 / 2 (0.0%) | 0 |
| `css/css-grid/grid-definition` | 18 / 42 (42.9%) | 0 |
| `css/css-grid/grid-items` | 66 / 190 (34.7%) | 0 |
| `css/css-grid/grid-lanes` | 8 / 10 (80.0%) | 0 |
| `css/css-grid/grid-lanes/abspos` | 5 / 34 (14.7%) | 0 |
| `css/css-grid/grid-lanes/alignment` | 22 / 138 (15.9%) | 0 |
| `css/css-grid/grid-lanes/animation` | 2 / 2 (100.0%) | 0 |
| `css/css-grid/grid-lanes/baseline` | 0 / 40 (0.0%) | 0 |
| `css/css-grid/grid-lanes/gap` | 0 / 6 (0.0%) | 0 |
| `css/css-grid/grid-lanes/grid-placement` | 0 / 14 (0.0%) | 0 |
| `css/css-grid/grid-lanes/intrinsic-sizing` | 4 / 68 (5.9%) | 1 |
| `css/css-grid/grid-lanes/invalidation` | 0 / 3 (0.0%) | 0 |
| `css/css-grid/grid-lanes/item-placement` | 1 / 23 (4.3%) | 1 |
| `css/css-grid/grid-lanes/item-placement/dense-packing` | 1 / 45 (2.2%) | 0 |
| `css/css-grid/grid-lanes/item-placement/fit-tolerance` | 3 / 17 (17.6%) | 2 |
| `css/css-grid/grid-lanes/item-placement/flow-tolerance` | 0 / 1 (0.0%) | 0 |
| `css/css-grid/grid-lanes/items` | 2 / 15 (13.3%) | 0 |
| `css/css-grid/grid-lanes/order` | 0 / 11 (0.0%) | 0 |
| `css/css-grid/grid-lanes/overflow` | 9 / 22 (40.9%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid-lanes/column` | 0 / 5 (0.0%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid-lanes/row` | 0 / 6 (0.0%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid-lanes/track-sizing` | 9 / 28 (32.1%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid/column` | 0 / 3 (0.0%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid/row` | 0 / 3 (0.0%) | 0 |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid/track-sizing` | 0 / 3 (0.0%) | 0 |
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
| `css/css-grid/grid-model` | 26 / 55 (47.3%) | 0 |
| `css/css-grid/implicit-grids` | 3 / 3 (100.0%) | 0 |
| `css/css-grid/layout-algorithm` | 21 / 42 (50.0%) | 0 |
| `css/css-grid/placement` | 14 / 17 (82.4%) | 0 |
| `css/css-grid/subgrid` | 31 / 102 (30.4%) | 2 |
| `css/css-position` | 39 / 114 (34.2%) | 2 |
| `css/css-position/multicol` | 0 / 8 (0.0%) | 0 |
| `css/css-position/multicol/static-position` | 0 / 8 (0.0%) | 0 |
| `css/css-position/overlay` | 4 / 9 (44.4%) | 2 |
| `css/css-position/static-position` | 3 / 36 (8.3%) | 0 |
| `css/css-position/sticky` | 37 / 75 (49.3%) | 1 |
| `css/css-sizing` | 81 / 229 (35.4%) | 4 |
| `css/css-sizing/aspect-ratio` | 105 / 269 (39.0%) | 2 |
| `css/css-sizing/contain-intrinsic-size` | 2 / 28 (7.1%) | 0 |
| `css/css-sizing/responsive-iframe` | 7 / 16 (43.8%) | 0 |
| `css/css-sizing/stretch` | 0 / 29 (0.0%) | 0 |
| `css/css-tables` | 67 / 126 (53.2%) | 0 |
| `css/css-tables/height-distribution` | 1 / 12 (8.3%) | 0 |
| `css/css-tables/paint` | 2 / 6 (33.3%) | 0 |
| `css/css-tables/tentative` | 2 / 20 (10.0%) | 0 |
| `css/css-tables/tentative/paint` | 3 / 6 (50.0%) | 2 |
| `css/css-transforms` | 201 / 410 (49.0%) | 32 |
| `css/css-transforms/animation` | 10 / 27 (37.0%) | 5 |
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
| `css/css-transforms/transform-origin` | 77 / 81 (95.1%) | 0 |
| `css/css-transforms/translate` | 19 / 19 (100.0%) | 0 |
| `css/css-transitions` | 2 / 5 (40.0%) | 0 |
| `css/css-transitions/render-blocking` | 1 / 1 (100.0%) | 0 |
| `css/cssom-view` | 6 / 11 (54.5%) | 0 |
