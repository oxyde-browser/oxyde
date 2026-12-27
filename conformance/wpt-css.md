# Web Platform Tests

Produced by `cargo run --release -p rutilium-wpt -- --publier css/css-flexbox css/css-grid css/css-position css/css-sizing css/css-tables css/css-box css/css-display css/css-align css/CSS2 css/cssom-view`, on the
`web-platform-tests/wpt` suite placed in `vendor/wpt`. Only the `testharness.js` tests
meant for a window are run; a file is "fully passing" when the harness
completes and all its subtests pass.

**Subtests passed: 9843 / 29836 (33.0%)** — fully passing files: 612 / 2364 (25.9%).

The subtest rate overestimates conformance: a file that crashes or that the harness
gives up on reports no subtest, so it makes none fail. The file rate is the more
honest of the two.

| Directory | Files passing | Subtests passed |
|---|---:|---:|
| `css/CSS2/abspos` | 0 / 4 | 1 / 6 (16.7%) |
| `css/CSS2/borders` | 0 / 1 | 0 / 0 (—) |
| `css/CSS2/floats` | 14 / 19 | 47 / 52 (90.4%) |
| `css/CSS2/floats-clear` | 0 / 1 | 0 / 0 (—) |
| `css/CSS2/linebox` | 3 / 6 | 15 / 45 (33.3%) |
| `css/CSS2/linebox/animations` | 0 / 1 | 0 / 0 (—) |
| `css/CSS2/normal-flow` | 26 / 31 | 117 / 137 (85.4%) |
| `css/CSS2/positioning` | 6 / 9 | 9 / 18 (50.0%) |
| `css/CSS2/syntax` | 0 / 1 | 288 / 1192 (24.2%) |
| `css/CSS2/tables` | 0 / 2 | 0 / 0 (—) |
| `css/CSS2/visudet` | 0 / 1 | 0 / 3 (0.0%) |
| `css/CSS2/visufx/animation` | 0 / 1 | 0 / 0 (—) |
| `css/css-align` | 0 / 5 | 6 / 34 (17.6%) |
| `css/css-align/abspos` | 0 / 69 | 156 / 1142 (13.7%) |
| `css/css-align/animation` | 0 / 6 | 0 / 0 (—) |
| `css/css-align/baseline-rules` | 1 / 4 | 10 / 20 (50.0%) |
| `css/css-align/blocks` | 0 / 38 | 196 / 538 (36.4%) |
| `css/css-align/content-distribution` | 2 / 17 | 121 / 495 (24.4%) |
| `css/css-align/content-distribution/baseline` | 4 / 20 | 42 / 124 (33.9%) |
| `css/css-align/default-alignment` | 1 / 19 | 140 / 747 (18.7%) |
| `css/css-align/gaps` | 7 / 20 | 127 / 162 (78.4%) |
| `css/css-align/multicol` | 0 / 1 | 0 / 32 (0.0%) |
| `css/css-align/parsing` | 2 / 50 | 196 / 768 (25.5%) |
| `css/css-align/self-alignment` | 1 / 16 | 160 / 731 (21.9%) |
| `css/css-box` | 1 / 3 | 27 / 33 (81.8%) |
| `css/css-box/animation` | 0 / 10 | 0 / 0 (—) |
| `css/css-box/margin-trim` | 2 / 10 | 7 / 42 (16.7%) |
| `css/css-box/margin-trim/computed-margin-values` | 0 / 1 | 0 / 4 (0.0%) |
| `css/css-box/parsing` | 10 / 29 | 98 / 255 (38.4%) |
| `css/css-display` | 11 / 25 | 30 / 57 (52.6%) |
| `css/css-display/accessibility` | 0 / 2 | 0 / 0 (—) |
| `css/css-display/animations` | 0 / 2 | 0 / 0 (—) |
| `css/css-display/display-visibility/tentative` | 0 / 5 | 8 / 45 (17.8%) |
| `css/css-display/focus` | 1 / 1 | 5 / 5 (100.0%) |
| `css/css-display/parsing` | 0 / 3 | 49 / 275 (17.8%) |
| `css/css-display/parsing/tentative` | 0 / 2 | 3 / 16 (18.8%) |
| `css/css-display/reading-flow` | 3 / 8 | 14 / 46 (30.4%) |
| `css/css-flexbox` | 78 / 187 | 1012 / 1814 (55.8%) |
| `css/css-flexbox/abspos` | 3 / 38 | 302 / 1389 (21.7%) |
| `css/css-flexbox/alignment` | 0 / 31 | 78 / 420 (18.6%) |
| `css/css-flexbox/animation` | 0 / 6 | 0 / 0 (—) |
| `css/css-flexbox/balance` | 1 / 10 | 15 / 68 (22.1%) |
| `css/css-flexbox/getcomputedstyle` | 51 / 76 | 53 / 81 (65.4%) |
| `css/css-flexbox/intrinsic-size` | 3 / 16 | 7 / 51 (13.7%) |
| `css/css-flexbox/parsing` | 8 / 30 | 61 / 335 (18.2%) |
| `css/css-grid` | 6 / 12 | 63 / 191 (33.0%) |
| `css/css-grid/abspos` | 5 / 58 | 417 / 3513 (11.9%) |
| `css/css-grid/alignment` | 63 / 287 | 554 / 1779 (31.1%) |
| `css/css-grid/alignment/self-baseline` | 0 / 1 | 0 / 12 (0.0%) |
| `css/css-grid/animation` | 0 / 13 | 0 / 8 (0.0%) |
| `css/css-grid/grid-definition` | 16 / 52 | 760 / 1322 (57.5%) |
| `css/css-grid/grid-items` | 17 / 53 | 507 / 996 (50.9%) |
| `css/css-grid/grid-lanes` | 1 / 2 | 6 / 35 (17.1%) |
| `css/css-grid/grid-lanes/animation` | 0 / 3 | 0 / 0 (—) |
| `css/css-grid/grid-lanes/intrinsic-sizing` | 0 / 1 | 0 / 7 (0.0%) |
| `css/css-grid/grid-lanes/invalidation` | 0 / 9 | 2 / 43 (4.7%) |
| `css/css-grid/grid-lanes/items` | 0 / 19 | 0 / 685 (0.0%) |
| `css/css-grid/grid-lanes/overflow` | 0 / 1 | 2 / 6 (33.3%) |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid-lanes/track-sizing` | 0 / 2 | 0 / 3 (0.0%) |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes` | 1 / 3 | 1 / 3 (33.3%) |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing` | 0 / 14 | 0 / 54 (0.0%) |
| `css/css-grid/grid-lanes/tentative/intrinsic-sizing` | 0 / 2 | 0 / 2 (0.0%) |
| `css/css-grid/grid-lanes/tentative/parsing` | 2 / 13 | 20 / 178 (11.2%) |
| `css/css-grid/grid-lanes/tentative/parsing/grid-subgridded-to-grid-lanes` | 0 / 2 | 0 / 28 (0.0%) |
| `css/css-grid/grid-lanes/track-sizing` | 0 / 1 | 0 / 1 (0.0%) |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat` | 0 / 19 | 1 / 62 (1.6%) |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat` | 0 / 13 | 0 / 33 (0.0%) |
| `css/css-grid/grid-model` | 11 / 23 | 144 / 190 (75.8%) |
| `css/css-grid/implicit-grids` | 2 / 6 | 42 / 56 (75.0%) |
| `css/css-grid/layout-algorithm` | 16 / 61 | 461 / 897 (51.4%) |
| `css/css-grid/parsing` | 4 / 60 | 453 / 1600 (28.3%) |
| `css/css-grid/placement` | 10 / 24 | 234 / 316 (74.1%) |
| `css/css-grid/subgrid` | 5 / 26 | 66 / 256 (25.8%) |
| `css/css-grid/test-plan` | 0 / 1 | 0 / 0 (—) |
| `css/css-position` | 27 / 50 | 154 / 332 (46.4%) |
| `css/css-position/animations` | 0 / 9 | 0 / 0 (—) |
| `css/css-position/overlay` | 1 / 6 | 9 / 28 (32.1%) |
| `css/css-position/overlay/animation` | 0 / 1 | 0 / 0 (—) |
| `css/css-position/parsing` | 9 / 22 | 88 / 166 (53.0%) |
| `css/css-position/static-position` | 1 / 2 | 22 / 28 (78.6%) |
| `css/css-position/sticky` | 5 / 34 | 21 / 86 (24.4%) |
| `css/css-sizing` | 15 / 54 | 372 / 828 (44.9%) |
| `css/css-sizing/animation` | 0 / 21 | 2 / 12 (16.7%) |
| `css/css-sizing/aspect-ratio` | 11 / 29 | 111 / 303 (36.6%) |
| `css/css-sizing/aspect-ratio/parsing` | 0 / 4 | 16 / 49 (32.7%) |
| `css/css-sizing/contain-intrinsic-size` | 5 / 27 | 92 / 288 (31.9%) |
| `css/css-sizing/contain-intrinsic-size/animation` | 0 / 1 | 0 / 0 (—) |
| `css/css-sizing/contain-intrinsic-size/parsing` | 0 / 3 | 24 / 88 (27.3%) |
| `css/css-sizing/parsing` | 2 / 29 | 137 / 361 (38.0%) |
| `css/css-sizing/responsive-iframe` | 1 / 8 | 1 / 8 (12.5%) |
| `css/css-sizing/responsive-iframe/parsing` | 1 / 2 | 5 / 10 (50.0%) |
| `css/css-sizing/stretch` | 13 / 50 | 198 / 1015 (19.5%) |
| `css/css-tables` | 32 / 90 | 277 / 450 (61.6%) |
| `css/css-tables/animations` | 0 / 1 | 0 / 0 (—) |
| `css/css-tables/height-distribution` | 2 / 5 | 14 / 20 (70.0%) |
| `css/css-tables/parsing` | 4 / 15 | 11 / 40 (27.5%) |
| `css/css-tables/tentative` | 4 / 23 | 208 / 334 (62.3%) |
| `css/css-tables/width-distribution` | 8 / 16 | 23 / 46 (50.0%) |
| `css/cssom-view` | 72 / 241 | 923 / 1879 (49.1%) |
| `css/cssom-view/parsing` | 1 / 3 | 2 / 7 (28.6%) |

## Files not fully passing

| File | Subtests | Cause |
|---|---:|---|
| `css/CSS2/abspos/abspos-in-block-in-inline-in-relpos-inline-002.html` | 0 / 2 |  |
| `css/CSS2/abspos/abspos-in-block-in-inline-in-relpos-inline.html` | 1 / 2 |  |
| `css/CSS2/abspos/adjacent-to-relpos-inline-in-inline-that-had-block.html` | 0 / 1 |  |
| `css/CSS2/abspos/adjacent-to-relpos-inline-that-had-block.html` | 0 / 1 |  |
| `css/CSS2/borders/discrete-no-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/CSS2/floats-clear/clear-no-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/CSS2/floats/computed-float-position-absolute.html` | 0 / 1 |  |
| `css/CSS2/floats/float-no-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/CSS2/floats/floats-in-inline-content-intrinsic-size-001.html` | 14 / 16 |  |
| `css/CSS2/floats/hit-test-floats-003.html` | 0 / 1 |  |
| `css/CSS2/floats/hit-test-floats-005.html` | 0 / 1 |  |
| `css/CSS2/linebox/animations/line-height-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/CSS2/linebox/inline-negative-margin-001.html` | 8 / 13 |  |
| `css/CSS2/linebox/vertical-align-top-bottom-001.html` | 4 / 20 |  |
| `css/CSS2/linebox/vertical-align-top-bottom-aligned-subtree-nested.html` | 0 / 9 |  |
| `css/CSS2/normal-flow/auto-margins-used-values-with-floats.tentative.html` | 0 / 6 |  |
| `css/CSS2/normal-flow/auto-margins-used-values.html` | 0 / 6 |  |
| `css/CSS2/normal-flow/block-in-inline-client-rects-001.html` | 2 / 3 |  |
| `css/CSS2/normal-flow/block-in-inline-hittest-float-002.html` | 0 / 5 |  |
| `css/CSS2/normal-flow/block-in-inline-self-collapsing-margin-001.html` | 4 / 6 |  |
| `css/CSS2/positioning/inline-static-position-001.html` | 2 / 6 |  |
| `css/CSS2/positioning/line-break-after-leading-float.html` | 0 / 1 |  |
| `css/CSS2/positioning/relpos-percentage-offset-anonymous-block.html` | 1 / 5 |  |
| `css/CSS2/syntax/colors-007.html` | 288 / 1192 |  |
| `css/CSS2/tables/border-collapse-no-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/CSS2/tables/empty-cells-no-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/CSS2/visudet/inline-block-baseline-with-block-in-inline-001.html` | 0 / 3 |  |
| `css/CSS2/visufx/animation/visibility-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-align/abspos/align-self-default-overflow-htb-ltr-htb.html` | 2 / 14 |  |
| `css/css-align/abspos/align-self-default-overflow-htb-ltr-vrl.html` | 2 / 14 |  |
| `css/css-align/abspos/align-self-default-overflow-htb-rtl-htb.html` | 2 / 14 |  |
| `css/css-align/abspos/align-self-default-overflow-htb-rtl-vrl.html` | 2 / 14 |  |
| `css/css-align/abspos/align-self-default-overflow-vrl-ltr-htb.html` | 0 / 14 |  |
| `css/css-align/abspos/align-self-default-overflow-vrl-ltr-vrl.html` | 0 / 14 |  |
| `css/css-align/abspos/align-self-default-overflow-vrl-rtl-htb.html` | 0 / 14 |  |
| `css/css-align/abspos/align-self-default-overflow-vrl-rtl-vrl.html` | 0 / 14 |  |
| `css/css-align/abspos/align-self-htb-ltr-htb.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-htb-ltr-vlr.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-htb-ltr-vrl.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-htb-rtl-htb.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-htb-rtl-vlr.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-htb-rtl-vrl.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-vlr-ltr-htb.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-vlr-ltr-vlr.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-vlr-ltr-vrl.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-vlr-rtl-htb.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-vlr-rtl-vlr.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-vlr-rtl-vrl.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-vrl-ltr-htb.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-vrl-ltr-vlr.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-vrl-ltr-vrl.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-vrl-rtl-htb.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-vrl-rtl-vlr.html` | 2 / 16 |  |
| `css/css-align/abspos/align-self-vrl-rtl-vrl.html` | 2 / 16 |  |
| `css/css-align/abspos/default-overflow-with-scroll.html` | 2 / 6 |  |
| `css/css-align/abspos/justify-self-default-overflow-htb-ltr-htb.html` | 2 / 14 |  |
| `css/css-align/abspos/justify-self-default-overflow-htb-ltr-vrl.html` | 2 / 14 |  |
| `css/css-align/abspos/justify-self-default-overflow-htb-rtl-htb.html` | 0 / 14 |  |
| `css/css-align/abspos/justify-self-default-overflow-htb-rtl-vrl.html` | 0 / 14 |  |
| `css/css-align/abspos/justify-self-default-overflow-vrl-ltr-htb.html` | 2 / 14 |  |
| `css/css-align/abspos/justify-self-default-overflow-vrl-ltr-vrl.html` | 2 / 14 |  |
| `css/css-align/abspos/justify-self-default-overflow-vrl-rtl-htb.html` | 0 / 14 |  |
| `css/css-align/abspos/justify-self-default-overflow-vrl-rtl-vrl.html` | 0 / 14 |  |
| `css/css-align/abspos/justify-self-htb-ltr-htb.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-htb-ltr-vlr.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-htb-ltr-vrl.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-htb-rtl-htb.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-htb-rtl-vlr.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-htb-rtl-vrl.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-static-position-htb-ltr-htb.html` | 6 / 14 |  |
| `css/css-align/abspos/justify-self-static-position-htb-rtl-htb.html` | 6 / 14 |  |
| `css/css-align/abspos/justify-self-static-position-vlr-ltr-vlr.html` | 6 / 14 |  |
| `css/css-align/abspos/justify-self-static-position-vrl-ltr-vrl.html` | 6 / 14 |  |
| `css/css-align/abspos/justify-self-vlr-ltr-htb.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-vlr-ltr-vlr.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-vlr-ltr-vrl.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-vlr-rtl-htb.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-vlr-rtl-vlr.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-vlr-rtl-vrl.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-vrl-ltr-htb.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-vrl-ltr-vlr.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-vrl-ltr-vrl.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-vrl-rtl-htb.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-vrl-rtl-vlr.html` | 2 / 20 |  |
| `css/css-align/abspos/justify-self-vrl-rtl-vrl.html` | 2 / 20 |  |
| `css/css-align/abspos/safe-align-self-htb.html` | 0 / 24 |  |
| `css/css-align/abspos/safe-align-self-vlr.html` | 0 / 24 |  |
| `css/css-align/abspos/safe-align-self-vrl.html` | 12 / 24 |  |
| `css/css-align/abspos/safe-justify-self-htb.html` | 6 / 24 |  |
| `css/css-align/abspos/safe-justify-self-vlr.html` | 6 / 24 |  |
| `css/css-align/abspos/safe-justify-self-vrl.html` | 6 / 24 |  |
| `css/css-align/abspos/stretch-intrinsic-size-htb-htb.html` | 3 / 12 |  |
| `css/css-align/abspos/stretch-intrinsic-size-htb-vrl.html` | 3 / 12 |  |
| `css/css-align/abspos/stretch-intrinsic-size-vrl-htb.html` | 3 / 12 |  |
| `css/css-align/abspos/stretch-intrinsic-size-vrl-vrl.html` | 3 / 12 |  |
| `css/css-align/abspos/table-align-self-stretch.html` | 0 / 8 |  |
| `css/css-align/abspos/table-justify-self-stretch.html` | 0 / 8 |  |
| `css/css-align/animation/align-no-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-align/animation/column-gap-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-align/animation/column-gap-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-align/animation/justify-no-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-align/animation/row-gap-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-align/animation/row-gap-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-align/baseline-of-overflow-clip.html` | 1 / 4 |  |
| `css/css-align/baseline-of-scrollable-004.html` | 1 / 3 |  |
| `css/css-align/baseline-of-single-axis-scroll-container.html` | 0 / 2 |  |
| `css/css-align/baseline-rules/first-baseline-block-in-inline-001.html` | 1 / 3 |  |
| `css/css-align/baseline-rules/synthesized-baseline-flexbox-001.html` | 3 / 7 |  |
| `css/css-align/baseline-rules/synthesized-baseline-grid-001.html` | 3 / 7 |  |
| `css/css-align/blocks/align-content-block-002.html` | 0 / 15 |  |
| `css/css-align/blocks/align-content-block-003.html` | 0 / 15 |  |
| `css/css-align/blocks/align-content-block-004.html` | 5 / 15 |  |
| `css/css-align/blocks/align-content-block-005.html` | 12 / 15 |  |
| `css/css-align/blocks/align-content-block-006.html` | 5 / 15 |  |
| `css/css-align/blocks/align-content-block-007.html` | 12 / 15 |  |
| `css/css-align/blocks/align-content-block-008.html` | 5 / 15 |  |
| `css/css-align/blocks/align-content-block-009.html` | 12 / 15 |  |
| `css/css-align/blocks/align-content-block-010.html` | 5 / 15 |  |
| `css/css-align/blocks/align-content-block-011.html` | 12 / 15 |  |
| `css/css-align/blocks/align-content-block-display-coverage.html` | 1 / 8 |  |
| `css/css-align/blocks/align-content-block-dynamic-change.html` | 0 / 3 |  |
| `css/css-align/blocks/align-content-block-float-001.html` | 1 / 4 |  |
| `css/css-align/blocks/align-content-block-simple-height-change.html` | 0 / 1 |  |
| `css/css-align/blocks/align-content-table-cell.html` | 4 / 7 |  |
| `css/css-align/blocks/justify-self-block-in-inline.html` | 1 / 2 |  |
| `css/css-align/blocks/justify-self-htb-ltr-htb.html` | 2 / 16 |  |
| `css/css-align/blocks/justify-self-htb-ltr-vlr.html` | 2 / 16 |  |
| `css/css-align/blocks/justify-self-htb-ltr-vrl.html` | 2 / 16 |  |
| `css/css-align/blocks/justify-self-htb-rtl-htb.html` | 2 / 16 |  |
| `css/css-align/blocks/justify-self-htb-rtl-vlr.html` | 2 / 16 |  |
| `css/css-align/blocks/justify-self-htb-rtl-vrl.html` | 2 / 16 |  |
| `css/css-align/blocks/justify-self-text-align-2.html` | 1 / 3 |  |
| `css/css-align/blocks/justify-self-vlr-ltr-htb.html` | 6 / 16 |  |
| `css/css-align/blocks/justify-self-vlr-ltr-vlr.html` | 6 / 16 |  |
| `css/css-align/blocks/justify-self-vlr-ltr-vrl.html` | 6 / 16 |  |
| `css/css-align/blocks/justify-self-vlr-rtl-htb.html` | 6 / 16 |  |
| `css/css-align/blocks/justify-self-vlr-rtl-vlr.html` | 6 / 16 |  |
| `css/css-align/blocks/justify-self-vlr-rtl-vrl.html` | 6 / 16 |  |
| `css/css-align/blocks/justify-self-vrl-ltr-htb.html` | 6 / 16 |  |
| `css/css-align/blocks/justify-self-vrl-ltr-vlr.html` | 6 / 16 |  |
| `css/css-align/blocks/justify-self-vrl-ltr-vrl.html` | 6 / 16 |  |
| `css/css-align/blocks/justify-self-vrl-rtl-htb.html` | 6 / 16 |  |
| `css/css-align/blocks/justify-self-vrl-rtl-vlr.html` | 6 / 16 |  |
| `css/css-align/blocks/justify-self-vrl-rtl-vrl.html` | 6 / 16 |  |
| `css/css-align/blocks/safe-justify-self-htb.html` | 12 / 24 |  |
| `css/css-align/blocks/safe-justify-self-vlr.html` | 12 / 24 |  |
| `css/css-align/blocks/safe-justify-self-vrl.html` | 12 / 24 |  |
| `css/css-align/content-distribution/baseline/align-content-block-002.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-align/content-distribution/baseline/align-content-block-003.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-align/content-distribution/baseline/align-content-block-004.html` | 1 / 2 |  |
| `css/css-align/content-distribution/baseline/align-content-block-006.html` | 1 / 2 |  |
| `css/css-align/content-distribution/baseline/align-content-block-008.html` | 1 / 2 |  |
| `css/css-align/content-distribution/baseline/align-content-block-010.html` | 1 / 2 |  |
| `css/css-align/content-distribution/baseline/align-content-computed.html` | 0 / 2 |  |
| `css/css-align/content-distribution/baseline/align-content-table-cell.html` | 0 / 1 |  |
| `css/css-align/content-distribution/baseline/align-content-valid.html` | 2 / 3 |  |
| `css/css-align/content-distribution/baseline/parse-align-content-001.html` | 0 / 3 |  |
| `css/css-align/content-distribution/baseline/parse-align-content-003.html` | 0 / 3 |  |
| `css/css-align/content-distribution/baseline/place-content-computed.html` | 0 / 9 |  |
| `css/css-align/content-distribution/baseline/place-content-shorthand-002.html` | 0 / 36 |  |
| `css/css-align/content-distribution/baseline/place-content-shorthand-006.html` | 24 / 36 |  |
| `css/css-align/content-distribution/baseline/place-content-shorthand.html` | 0 / 6 |  |
| `css/css-align/content-distribution/baseline/place-content-valid.html` | 4 / 9 |  |
| `css/css-align/content-distribution/parse-align-content-001.html` | 0 / 15 |  |
| `css/css-align/content-distribution/parse-align-content-002.html` | 0 / 7 |  |
| `css/css-align/content-distribution/parse-align-content-003.html` | 0 / 15 |  |
| `css/css-align/content-distribution/parse-align-content-004.html` | 0 / 40 |  |
| `css/css-align/content-distribution/parse-align-content-005.html` | 0 / 3 |  |
| `css/css-align/content-distribution/parse-justify-content-001.html` | 0 / 17 |  |
| `css/css-align/content-distribution/parse-justify-content-002.html` | 0 / 7 |  |
| `css/css-align/content-distribution/parse-justify-content-003.html` | 0 / 17 |  |
| `css/css-align/content-distribution/parse-justify-content-004.html` | 0 / 41 |  |
| `css/css-align/content-distribution/parse-justify-content-005.html` | 0 / 3 |  |
| `css/css-align/content-distribution/place-content-shorthand-001.html` | 0 / 15 |  |
| `css/css-align/content-distribution/place-content-shorthand-002.html` | 0 / 180 |  |
| `css/css-align/content-distribution/place-content-shorthand-003.html` | 0 / 2 |  |
| `css/css-align/content-distribution/place-content-shorthand-005.html` | 0 / 2 |  |
| `css/css-align/content-distribution/place-content-shorthand-006.html` | 110 / 120 |  |
| `css/css-align/default-alignment/justify-items-legacy-001.html` | 0 / 1 |  |
| `css/css-align/default-alignment/parse-align-items-001.html` | 0 / 17 |  |
| `css/css-align/default-alignment/parse-align-items-002.html` | 0 / 7 |  |
| `css/css-align/default-alignment/parse-align-items-003.html` | 0 / 17 |  |
| `css/css-align/default-alignment/parse-align-items-004.html` | 0 / 29 |  |
| `css/css-align/default-alignment/parse-align-items-005.html` | 0 / 3 |  |
| `css/css-align/default-alignment/parse-justify-items-001.html` | 0 / 22 |  |
| `css/css-align/default-alignment/parse-justify-items-002.html` | 0 / 7 |  |
| `css/css-align/default-alignment/parse-justify-items-003.html` | 0 / 22 |  |
| `css/css-align/default-alignment/parse-justify-items-004.html` | 0 / 32 |  |
| `css/css-align/default-alignment/parse-justify-items-005.html` | 0 / 3 |  |
| `css/css-align/default-alignment/parse-justify-items-006.html` | 0 / 3 |  |
| `css/css-align/default-alignment/place-items-shorthand-001.html` | 0 / 17 |  |
| `css/css-align/default-alignment/place-items-shorthand-002.html` | 0 / 374 |  |
| `css/css-align/default-alignment/place-items-shorthand-003.html` | 0 / 2 |  |
| `css/css-align/default-alignment/place-items-shorthand-005.html` | 0 / 2 |  |
| `css/css-align/default-alignment/place-items-shorthand-006.html` | 132 / 168 |  |
| `css/css-align/default-alignment/shorthand-serialization-001.html` | 4 / 17 |  |
| `css/css-align/flow-start-and-end-serialization.html` | 0 / 9 |  |
| `css/css-align/gaps/column-gap-parsing-001.html` | 16 / 18 |  |
| `css/css-align/gaps/gap-animation-001.html` | 0 / 1 |  |
| `css/css-align/gaps/gap-animation-002.html` | 0 / 1 |  |
| `css/css-align/gaps/gap-animation-003.html` | 0 / 1 |  |
| `css/css-align/gaps/gap-animation-004.html` | 0 / 1 |  |
| `css/css-align/gaps/gap-parsing-001.html` | 22 / 26 |  |
| `css/css-align/gaps/gap-parsing-002.html` | 6 / 16 |  |
| `css/css-align/gaps/gap-serialization-cssom.html` | 1 / 3 |  |
| `css/css-align/gaps/grid-column-gap-parsing-001.html` | 16 / 18 |  |
| `css/css-align/gaps/grid-gap-parsing-001.html` | 22 / 26 |  |
| `css/css-align/gaps/grid-row-gap-parsing-001.html` | 16 / 18 |  |
| `css/css-align/gaps/legacy-gap-aliases-001.html` | 0 / 3 |  |
| `css/css-align/gaps/row-gap-parsing-001.html` | 16 / 18 |  |
| `css/css-align/inheritance.html` | 4 / 16 |  |
| `css/css-align/multicol/align-content-multicol.html` | 0 / 32 |  |
| `css/css-align/parsing/align-content-computed.html` | 0 / 16 |  |
| `css/css-align/parsing/align-content-invalid.html` | 0 / 37 |  |
| `css/css-align/parsing/align-items-computed.html` | 0 / 19 |  |
| `css/css-align/parsing/align-items-invalid.html` | 0 / 30 |  |
| `css/css-align/parsing/align-items-valid.html` | 19 / 20 |  |
| `css/css-align/parsing/align-self-computed.html` | 0 / 20 |  |
| `css/css-align/parsing/align-self-invalid.html` | 0 / 28 |  |
| `css/css-align/parsing/align-self-valid.html` | 20 / 21 |  |
| `css/css-align/parsing/column-gap-computed.html` | 2 / 5 |  |
| `css/css-align/parsing/column-gap-invalid.html` | 0 / 5 |  |
| `css/css-align/parsing/column-gap-valid.html` | 5 / 6 |  |
| `css/css-align/parsing/gap-computed.html` | 0 / 11 |  |
| `css/css-align/parsing/gap-invalid.html` | 0 / 4 |  |
| `css/css-align/parsing/gap-shorthand.html` | 0 / 12 |  |
| `css/css-align/parsing/gap-valid.html` | 5 / 9 |  |
| `css/css-align/parsing/grid-column-gap-computed.html` | 0 / 5 |  |
| `css/css-align/parsing/grid-column-gap-invalid.html` | 0 / 5 |  |
| `css/css-align/parsing/grid-column-gap-valid.html` | 5 / 6 |  |
| `css/css-align/parsing/grid-gap-computed.html` | 0 / 11 |  |
| `css/css-align/parsing/grid-gap-invalid.html` | 0 / 4 |  |
| `css/css-align/parsing/grid-gap-shorthand.html` | 0 / 12 |  |
| `css/css-align/parsing/grid-gap-valid.html` | 5 / 9 |  |
| `css/css-align/parsing/grid-row-gap-computed.html` | 0 / 6 |  |
| `css/css-align/parsing/grid-row-gap-invalid.html` | 0 / 4 |  |
| `css/css-align/parsing/grid-row-gap-valid.html` | 4 / 5 |  |
| `css/css-align/parsing/justify-content-computed.html` | 0 / 18 |  |
| `css/css-align/parsing/justify-content-invalid.html` | 0 / 36 |  |
| `css/css-align/parsing/justify-items-computed.html` | 0 / 26 |  |
| `css/css-align/parsing/justify-items-invalid.html` | 0 / 24 |  |
| `css/css-align/parsing/justify-items-valid.html` | 22 / 26 |  |
| `css/css-align/parsing/justify-self-computed.html` | 0 / 22 |  |
| `css/css-align/parsing/justify-self-invalid.html` | 0 / 23 |  |
| `css/css-align/parsing/justify-self-valid.html` | 22 / 23 |  |
| `css/css-align/parsing/place-content-computed.html` | 0 / 16 |  |
| `css/css-align/parsing/place-content-invalid.html` | 0 / 10 |  |
| `css/css-align/parsing/place-content-shorthand.html` | 0 / 9 |  |
| `css/css-align/parsing/place-content-valid.html` | 14 / 17 |  |
| `css/css-align/parsing/place-items-computed.html` | 0 / 25 |  |
| `css/css-align/parsing/place-items-invalid.html` | 0 / 17 |  |
| `css/css-align/parsing/place-items-shorthand.html` | 0 / 18 |  |
| `css/css-align/parsing/place-items-valid.html` | 16 / 24 |  |
| `css/css-align/parsing/place-self-computed.html` | 0 / 23 |  |
| `css/css-align/parsing/place-self-invalid.html` | 0 / 11 |  |
| `css/css-align/parsing/place-self-shorthand.html` | 0 / 18 |  |
| `css/css-align/parsing/place-self-valid.html` | 16 / 23 |  |
| `css/css-align/parsing/row-gap-computed.html` | 3 / 6 |  |
| `css/css-align/parsing/row-gap-invalid.html` | 0 / 4 |  |
| `css/css-align/parsing/row-gap-valid.html` | 4 / 5 |  |
| `css/css-align/self-alignment/parse-align-self-001.html` | 0 / 18 |  |
| `css/css-align/self-alignment/parse-align-self-002.html` | 0 / 7 |  |
| `css/css-align/self-alignment/parse-align-self-003.html` | 0 / 18 |  |
| `css/css-align/self-alignment/parse-align-self-004.html` | 0 / 28 |  |
| `css/css-align/self-alignment/parse-align-self-005.html` | 0 / 3 |  |
| `css/css-align/self-alignment/parse-justify-self-001.html` | 0 / 20 |  |
| `css/css-align/self-alignment/parse-justify-self-002.html` | 0 / 7 |  |
| `css/css-align/self-alignment/parse-justify-self-003.html` | 0 / 20 |  |
| `css/css-align/self-alignment/parse-justify-self-004.html` | 0 / 26 |  |
| `css/css-align/self-alignment/parse-justify-self-005.html` | 0 / 3 |  |
| `css/css-align/self-alignment/place-self-shorthand-001.html` | 0 / 18 |  |
| `css/css-align/self-alignment/place-self-shorthand-002.html` | 0 / 360 |  |
| `css/css-align/self-alignment/place-self-shorthand-003.html` | 0 / 2 |  |
| `css/css-align/self-alignment/place-self-shorthand-005.html` | 0 / 2 |  |
| `css/css-align/self-alignment/place-self-shorthand-006.html` | 156 / 195 |  |
| `css/css-box/animation/margin-bottom-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-box/animation/margin-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-box/animation/margin-left-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-box/animation/margin-right-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-box/animation/margin-top-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-box/animation/padding-bottom-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-box/animation/padding-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-box/animation/padding-left-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-box/animation/padding-right-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-box/animation/padding-top-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-box/inheritance.html` | 22 / 24 |  |
| `css/css-box/margin-trim/block-container-block-end-last-child-with-border.html` | 0 / 2 |  |
| `css/css-box/margin-trim/block-container-block-end-nested-last-child-with-border.html` | 0 / 3 |  |
| `css/css-box/margin-trim/block-container-block-end-propagation-boundaries.html` | 0 / 10 |  |
| `css/css-box/margin-trim/block-container-block-end-self-collapsing-children-nested-at-bottom.html` | 0 / 7 |  |
| `css/css-box/margin-trim/block-container-block-end-self-collapsing-children-nested-margin-trim.html` | 0 / 1 |  |
| `css/css-box/margin-trim/block-container-block-end-self-collapsing-children-offsets-nested-multiple-times.html` | 0 / 1 |  |
| `css/css-box/margin-trim/block-container-block-end-self-collapsing-children-offsets-vert-lr.html` | 1 / 3 |  |
| `css/css-box/margin-trim/computed-margin-values/block-container-style-change-triggers-layout-block.html` | 0 / 4 |  |
| `css/css-box/margin-trim/margin-trim-computed-value.html` | 0 / 9 |  |
| `css/css-box/negative-margin.html` | 4 / 8 |  |
| `css/css-box/parsing/clear-computed.html` | 4 / 6 |  |
| `css/css-box/parsing/clear-invalid.html` | 0 / 2 |  |
| `css/css-box/parsing/float-computed.html` | 3 / 5 |  |
| `css/css-box/parsing/float-invalid.html` | 0 / 3 |  |
| `css/css-box/parsing/height-invalid.html` | 0 / 10 |  |
| `css/css-box/parsing/margin-computed.html` | 4 / 8 |  |
| `css/css-box/parsing/margin-invalid.html` | 0 / 7 |  |
| `css/css-box/parsing/margin-shorthand.html` | 0 / 20 |  |
| `css/css-box/parsing/margin-trim-computed.html` | 0 / 6 |  |
| `css/css-box/parsing/margin-trim.html` | 4 / 21 |  |
| `css/css-box/parsing/max-height-invalid.html` | 0 / 12 |  |
| `css/css-box/parsing/max-width-invalid.html` | 0 / 12 |  |
| `css/css-box/parsing/overflow-invalid.html` | 0 / 6 |  |
| `css/css-box/parsing/padding-computed.html` | 5 / 13 |  |
| `css/css-box/parsing/padding-invalid.html` | 0 / 10 |  |
| `css/css-box/parsing/padding-shorthand.html` | 0 / 20 |  |
| `css/css-box/parsing/padding-valid.html` | 10 / 11 |  |
| `css/css-box/parsing/visibility-invalid.html` | 0 / 2 |  |
| `css/css-box/parsing/width-invalid.html` | 0 / 13 |  |
| `css/css-display/accessibility/display-contents-role-and-label.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-display/accessibility/display-contents-widget-container-roles.html` | 0 / 0 | harness: Uncaught TypeError: .attachInternals is not a function (it is undefined) |
| `css/css-display/animations/display-interpolation-none.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-display/animations/display-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-display/display-contents-blockify-dynamic.html` | 0 / 3 |  |
| `css/css-display/display-contents-computed-style.html` | 3 / 5 |  |
| `css/css-display/display-contents-pseudo-click-target.html` | 0 / 1 |  |
| `css/css-display/display-contents-slot-reassignment.html` | 0 / 2 |  |
| `css/css-display/display-contents-svg-tspan-child-character-positions.html` | 0 / 1 |  |
| `css/css-display/display-contents-svg-tspan-child-display-changed.html` | 0 / 1 |  |
| `css/css-display/display-contents-svg-tspan-child-removed.html` | 0 / 1 |  |
| `css/css-display/display-contents-svg-tspan-child-text-inserted.html` | 0 / 1 |  |
| `css/css-display/display-contents-text-line-height-quirks.html` | 2 / 3 |  |
| `css/css-display/display-first-letter-001.html` | 0 / 1 |  |
| `css/css-display/display-first-line-001.html` | 0 / 1 |  |
| `css/css-display/display-initial.html` | 5 / 6 |  |
| `css/css-display/display-math-on-non-mathml-elements.html` | 2 / 10 |  |
| `css/css-display/display-math-on-pseudo-elements-001.html` | 3 / 6 |  |
| `css/css-display/display-visibility/tentative/display-visibility-computed.html` | 0 / 2 |  |
| `css/css-display/display-visibility/tentative/display-visibility-inheritance.html` | 0 / 2 |  |
| `css/css-display/display-visibility/tentative/display-visibility-invalid.html` | 0 / 9 |  |
| `css/css-display/display-visibility/tentative/display-visibility-none-computation.html` | 2 / 24 |  |
| `css/css-display/display-visibility/tentative/display-visibility-valid.html` | 6 / 8 |  |
| `css/css-display/parsing/display-computed.html` | 13 / 112 |  |
| `css/css-display/parsing/display-invalid.html` | 0 / 55 |  |
| `css/css-display/parsing/display-valid.html` | 36 / 108 |  |
| `css/css-display/parsing/tentative/display-computed.html` | 0 / 10 |  |
| `css/css-display/parsing/tentative/display-valid.html` | 3 / 6 |  |
| `css/css-display/reading-flow/reading-flow-computed.html` | 0 / 7 |  |
| `css/css-display/reading-flow/reading-flow-grid-lanes-computed.tentative.html` | 0 / 3 |  |
| `css/css-display/reading-flow/reading-flow-invalid.html` | 0 / 9 |  |
| `css/css-display/reading-flow/reading-order-computed.html` | 0 / 4 |  |
| `css/css-display/reading-flow/reading-order-invalid.html` | 0 / 9 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-content-001.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-001.html` | 12 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-002.html` | 8 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-003.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-004.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-005.html` | 12 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-006.html` | 8 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-007.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-008.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-rtl-001.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-rtl-002.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-rtl-003.html` | 8 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-rtl-004.html` | 8 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-vertWM-001.html` | 8 / 28 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-vertWM-002.html` | 8 / 28 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-vertWM-003.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-align-self-vertWM-004.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-justify-content-001.html` | 12 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-justify-content-002.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-justify-content-003.html` | 6 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-justify-content-004.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-justify-content-005.html` | 14 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-justify-content-006.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-justify-content-007.html` | 8 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-justify-content-008.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-justify-content-rtl-001.html` | 6 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-justify-content-rtl-002.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-justify-content-vertWM-001.html` | 0 / 24 |  |
| `css/css-flexbox/abspos/flex-abspos-staticpos-justify-content-vertWM-002.html` | 6 / 24 |  |
| `css/css-flexbox/abspos/position-absolute-001.html` | 21 / 120 |  |
| `css/css-flexbox/abspos/position-absolute-002.html` | 12 / 17 |  |
| `css/css-flexbox/abspos/position-absolute-003.html` | 8 / 16 |  |
| `css/css-flexbox/abspos/position-absolute-012.html` | 24 / 96 |  |
| `css/css-flexbox/abspos/position-absolute-013.html` | 110 / 432 |  |
| `css/css-flexbox/abspos/position-absolute-015.html` | 0 / 1 |  |
| `css/css-flexbox/align-content-horiz-002.html` | 52 / 72 |  |
| `css/css-flexbox/align-content-rounding.html` | 0 / 1 |  |
| `css/css-flexbox/align-content-stretch-rounding.html` | 0 / 1 |  |
| `css/css-flexbox/align-content-vert-001b.html` | 17 / 72 |  |
| `css/css-flexbox/align-content-vert-002.html` | 52 / 72 |  |
| `css/css-flexbox/align-content-wmvert-001.html` | 15 / 72 |  |
| `css/css-flexbox/align-content-wrap-001.html` | 10 / 13 |  |
| `css/css-flexbox/align-content-wrap-002.html` | 4 / 6 |  |
| `css/css-flexbox/align-content-wrap-003.html` | 24 / 44 |  |
| `css/css-flexbox/align-content-wrap-005.html` | 0 / 8 |  |
| `css/css-flexbox/align-items-baseline-column-horz.html` | 1 / 5 |  |
| `css/css-flexbox/align-items-baseline-column-vert-lr-flexbox-item.html` | 1 / 2 |  |
| `css/css-flexbox/align-items-baseline-column-vert-lr-grid-item.html` | 1 / 2 |  |
| `css/css-flexbox/align-items-baseline-column-vert-lr-items.html` | 1 / 2 |  |
| `css/css-flexbox/align-items-baseline-column-vert-lr-table-item.html` | 1 / 2 |  |
| `css/css-flexbox/align-items-baseline-column-vert-rl-flexbox-item.html` | 0 / 2 |  |
| `css/css-flexbox/align-items-baseline-column-vert-rl-grid-item.html` | 0 / 2 |  |
| `css/css-flexbox/align-items-baseline-column-vert-rl-items.html` | 0 / 2 |  |
| `css/css-flexbox/align-items-baseline-column-vert-rl-table-item.html` | 0 / 2 |  |
| `css/css-flexbox/align-items-baseline-column-vert.html` | 1 / 3 |  |
| `css/css-flexbox/align-items-baseline-row-horz.html` | 1 / 3 |  |
| `css/css-flexbox/align-items-baseline-row-vert.html` | 0 / 5 |  |
| `css/css-flexbox/align-items-baseline-vert-lr-column-horz-flexbox-item.html` | 1 / 2 |  |
| `css/css-flexbox/align-items-baseline-vert-lr-column-horz-grid-item.html` | 1 / 2 |  |
| `css/css-flexbox/align-items-baseline-vert-lr-column-horz-items.html` | 1 / 2 |  |
| `css/css-flexbox/align-items-baseline-vert-lr-column-horz-table-item.html` | 0 / 1 |  |
| `css/css-flexbox/align-items-baseline-vert-rl-column-horz-flexbox-item.html` | 1 / 2 |  |
| `css/css-flexbox/align-items-baseline-vert-rl-column-horz-grid-item.html` | 1 / 2 |  |
| `css/css-flexbox/align-items-baseline-vert-rl-column-horz-items.html` | 1 / 2 |  |
| `css/css-flexbox/align-items-baseline-vert-rl-column-horz-table-item.html` | 0 / 1 |  |
| `css/css-flexbox/align-self-baseline-with-flex-wrap.html` | 2 / 16 |  |
| `css/css-flexbox/alignment/flex-align-baseline-001.html` | 1 / 6 |  |
| `css/css-flexbox/alignment/flex-align-baseline-002.html` | 0 / 6 |  |
| `css/css-flexbox/alignment/flex-align-baseline-003.html` | 0 / 6 |  |
| `css/css-flexbox/alignment/flex-align-baseline-004.html` | 1 / 6 |  |
| `css/css-flexbox/alignment/flex-align-baseline-005.html` | 1 / 3 |  |
| `css/css-flexbox/alignment/flex-align-baseline-006.html` | 0 / 3 |  |
| `css/css-flexbox/alignment/flex-align-baseline-007.html` | 0 / 3 |  |
| `css/css-flexbox/alignment/flex-align-baseline-fieldset-001.html` | 2 / 4 |  |
| `css/css-flexbox/alignment/flex-align-baseline-fieldset-002.html` | 0 / 4 |  |
| `css/css-flexbox/alignment/flex-align-baseline-fieldset-003.html` | 0 / 4 |  |
| `css/css-flexbox/alignment/flex-align-baseline-flex-001.html` | 24 / 48 |  |
| `css/css-flexbox/alignment/flex-align-baseline-flex-002.html` | 0 / 48 |  |
| `css/css-flexbox/alignment/flex-align-baseline-flex-003.html` | 8 / 16 |  |
| `css/css-flexbox/alignment/flex-align-baseline-flex-004.html` | 0 / 16 |  |
| `css/css-flexbox/alignment/flex-align-baseline-grid-001.html` | 6 / 12 |  |
| `css/css-flexbox/alignment/flex-align-baseline-grid-002.html` | 0 / 12 |  |
| `css/css-flexbox/alignment/flex-align-baseline-grid-003.html` | 0 / 12 |  |
| `css/css-flexbox/alignment/flex-align-baseline-line-clamp-001.tentative.html` | 13 / 26 |  |
| `css/css-flexbox/alignment/flex-align-baseline-line-clamp-002.tentative.html` | 0 / 24 |  |
| `css/css-flexbox/alignment/flex-align-baseline-line-clamp-003.tentative.html` | 0 / 24 |  |
| `css/css-flexbox/alignment/flex-align-baseline-multicol-001.html` | 6 / 12 |  |
| `css/css-flexbox/alignment/flex-align-baseline-multicol-002.html` | 0 / 12 |  |
| `css/css-flexbox/alignment/flex-align-baseline-multicol-003.html` | 0 / 12 |  |
| `css/css-flexbox/alignment/flex-align-baseline-overflow-001.html` | 6 / 12 |  |
| `css/css-flexbox/alignment/flex-align-baseline-overflow-002.html` | 3 / 12 |  |
| `css/css-flexbox/alignment/flex-align-baseline-overflow-003.html` | 3 / 12 |  |
| `css/css-flexbox/alignment/flex-align-baseline-table-001.html` | 4 / 8 |  |
| `css/css-flexbox/alignment/flex-align-baseline-table-002.html` | 0 / 4 |  |
| `css/css-flexbox/alignment/flex-align-baseline-table-003.html` | 0 / 4 |  |
| `css/css-flexbox/alignment/flex-content-alignment-with-abspos-001.html` | 0 / 1 |  |
| `css/css-flexbox/alignment/multiline-align-self.html` | 0 / 48 |  |
| `css/css-flexbox/animation/discrete-no-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-flexbox/animation/flex-basis-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-flexbox/animation/flex-basis-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-flexbox/animation/flex-grow-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-flexbox/animation/flex-shrink-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-flexbox/animation/order-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-flexbox/balance/balance-negative-margin-002.html` | 1 / 4 |  |
| `css/css-flexbox/balance/flex-flow-invalid.html` | 0 / 6 |  |
| `css/css-flexbox/balance/flex-flow-shorthand.html` | 0 / 9 |  |
| `css/css-flexbox/balance/flex-flow-valid.html` | 4 / 9 |  |
| `css/css-flexbox/balance/flex-line-count-computed.html` | 0 / 4 |  |
| `css/css-flexbox/balance/flex-line-count-invalid.html` | 0 / 5 |  |
| `css/css-flexbox/balance/flex-wrap-computed.html` | 3 / 8 |  |
| `css/css-flexbox/balance/flex-wrap-invalid.html` | 0 / 13 |  |
| `css/css-flexbox/balance/flex-wrap-valid.html` | 5 / 8 |  |
| `css/css-flexbox/canvas-dynamic-change-001.html` | 0 / 1 |  |
| `css/css-flexbox/checkbox-percentage-width-in-flex.html` | 0 / 4 |  |
| `css/css-flexbox/column-reverse-wrap-auto-margins-001.html` | 0 / 3 |  |
| `css/css-flexbox/flex-aspect-ratio-img-column-011.html` | 4 / 10 |  |
| `css/css-flexbox/flex-aspect-ratio-img-column-017.html` | 0 / 1 |  |
| `css/css-flexbox/flex-aspect-ratio-img-row-005.html` | 1 / 4 |  |
| `css/css-flexbox/flex-aspect-ratio-img-row-013.html` | 0 / 5 |  |
| `css/css-flexbox/flex-base-size-ignores-min-max-width-001.html` | 0 / 4 |  |
| `css/css-flexbox/flex-base-size-ignores-min-max-width-003.html` | 0 / 4 |  |
| `css/css-flexbox/flex-basis-009.html` | 0 / 1 |  |
| `css/css-flexbox/flex-basis-013.html` | 0 / 20 |  |
| `css/css-flexbox/flex-basis-014.html` | 6 / 9 |  |
| `css/css-flexbox/flex-basis-content-percentage-height.html` | 2 / 4 |  |
| `css/css-flexbox/flex-basis-intrinsics-001.html` | 6 / 12 |  |
| `css/css-flexbox/flex-basis-min-content-dynamic-001.html` | 0 / 1 |  |
| `css/css-flexbox/flex-container-max-content-002.tentative.html` | 8 / 24 |  |
| `css/css-flexbox/flex-container-min-content-002.tentative.html` | 7 / 24 |  |
| `css/css-flexbox/flex-factor-less-than-one.html` | 12 / 22 |  |
| `css/css-flexbox/flex-flow-013.html` | 3 / 12 |  |
| `css/css-flexbox/flex-item-compressible-001.html` | 0 / 15 |  |
| `css/css-flexbox/flex-item-compressible-002.html` | 0 / 15 |  |
| `css/css-flexbox/flex-item-contains-strict.html` | 4 / 8 |  |
| `css/css-flexbox/flex-item-percentage-height-img-001.html` | 0 / 2 |  |
| `css/css-flexbox/flex-minimum-height-flex-items-012.html` | 0 / 1 |  |
| `css/css-flexbox/flex-minimum-height-flex-items-025.html` | 0 / 4 |  |
| `css/css-flexbox/flex-minimum-size-002.html` | 0 / 1 |  |
| `css/css-flexbox/flex-minimum-size-003.html` | 0 / 2 |  |
| `css/css-flexbox/flex-minimum-width-flex-items-014.html` | 1 / 6 |  |
| `css/css-flexbox/flex-one-sets-flex-basis-to-zero-px.html` | 9 / 18 |  |
| `css/css-flexbox/flex-shorthand-calc.html` | 0 / 4 |  |
| `css/css-flexbox/flex-wrap-column-grow.html` | 0 / 3 |  |
| `css/css-flexbox/flexbox-baseline-wrap-reverse-unequal-lines.html` | 0 / 1 |  |
| `css/css-flexbox/flexbox-justify-content-wmvert-002.html` | 2 / 4 |  |
| `css/css-flexbox/flexbox-justify-content-wmvert-003.html` | 2 / 4 |  |
| `css/css-flexbox/flexbox-min-height-auto-004.html` | 1 / 4 |  |
| `css/css-flexbox/flexbox_justifycontent-rtl-001.html` | 5 / 12 |  |
| `css/css-flexbox/flexbox_justifycontent-rtl-002.html` | 0 / 12 |  |
| `css/css-flexbox/flexitem-stretch-image.html` | 0 / 1 |  |
| `css/css-flexbox/gap-018.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-content-center.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-content-flex-end.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-content-flex-start.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-content-space-around.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-content-space-between.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-items-baseline.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-items-center.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-items-flex-end.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-items-flex-start.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-items-invalid.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-items-stretch.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-self-baseline.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-self-center.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-self-flex-end.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-self-flex-start.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-self-invalid.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_align-self-stretch.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_display-inline.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_justify-content-center.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_justify-content-flex-end.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_justify-content-flex-start.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_justify-content-space-around.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_justify-content-space-between.html` | 0 / 1 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_min-auto-size-animated.html` | 0 / 3 |  |
| `css/css-flexbox/getcomputedstyle/flexbox_computedstyle_min-auto-size.html` | 2 / 4 |  |
| `css/css-flexbox/hittest-overlapping-order.html` | 0 / 1 |  |
| `css/css-flexbox/hittest-overlapping-relative.html` | 0 / 1 |  |
| `css/css-flexbox/image-as-flexitem-size-001.html` | 14 / 18 |  |
| `css/css-flexbox/image-as-flexitem-size-001v.html` | 14 / 18 |  |
| `css/css-flexbox/image-as-flexitem-size-002.html` | 13 / 18 |  |
| `css/css-flexbox/image-as-flexitem-size-002v.html` | 13 / 18 |  |
| `css/css-flexbox/image-as-flexitem-size-003.html` | 11 / 18 |  |
| `css/css-flexbox/image-as-flexitem-size-003v.html` | 11 / 18 |  |
| `css/css-flexbox/image-as-flexitem-size-004.html` | 13 / 18 |  |
| `css/css-flexbox/image-as-flexitem-size-004v.html` | 13 / 18 |  |
| `css/css-flexbox/image-as-flexitem-size-006.html` | 8 / 18 |  |
| `css/css-flexbox/image-as-flexitem-size-006v.html` | 8 / 18 |  |
| `css/css-flexbox/image-as-flexitem-size-007.html` | 13 / 18 |  |
| `css/css-flexbox/image-as-flexitem-size-007v.html` | 13 / 18 |  |
| `css/css-flexbox/inheritance.html` | 12 / 20 |  |
| `css/css-flexbox/inline-flexbox-wrap-vertically-width-calculation.html` | 2 / 16 |  |
| `css/css-flexbox/intrinsic-size/col-wrap-005.html` | 0 / 1 |  |
| `css/css-flexbox/intrinsic-size/col-wrap-018.html` | 0 / 1 |  |
| `css/css-flexbox/intrinsic-size/col-wrap-019.html` | 0 / 1 |  |
| `css/css-flexbox/intrinsic-size/col-wrap-baseline-001.html` | 0 / 4 |  |
| `css/css-flexbox/intrinsic-size/col-wrap-calc-size-001.html` | 0 / 2 |  |
| `css/css-flexbox/intrinsic-size/col-wrap-dynamic-002.html` | 0 / 2 |  |
| `css/css-flexbox/intrinsic-size/col-wrap-percentage-001.html` | 0 / 1 |  |
| `css/css-flexbox/intrinsic-size/percentage-gap-001.html` | 0 / 2 |  |
| `css/css-flexbox/intrinsic-size/row-005.html` | 0 / 9 |  |
| `css/css-flexbox/intrinsic-size/row-008.html` | 0 / 11 |  |
| `css/css-flexbox/intrinsic-size/row-compat-001.html` | 2 / 3 |  |
| `css/css-flexbox/intrinsic-size/row-use-cases-001.html` | 2 / 6 |  |
| `css/css-flexbox/intrinsic-size/row-wrap-001.html` | 0 / 5 |  |
| `css/css-flexbox/intrinsic-width-orthogonal-writing-mode.html` | 1 / 3 |  |
| `css/css-flexbox/justify-content-007.html` | 0 / 1 |  |
| `css/css-flexbox/justify-content-rounding.html` | 0 / 1 |  |
| `css/css-flexbox/main-axis-margin-rounding.html` | 0 / 1 |  |
| `css/css-flexbox/negative-overflow-002.html` | 0 / 72 |  |
| `css/css-flexbox/negative-overflow-003.html` | 0 / 48 |  |
| `css/css-flexbox/negative-overflow-004-no-padding.html` | 0 / 96 |  |
| `css/css-flexbox/negative-overflow.html` | 6 / 11 |  |
| `css/css-flexbox/orthogonal-writing-modes-and-intrinsic-sizing.html` | 1 / 2 |  |
| `css/css-flexbox/parsing/flex-basis-computed.html` | 7 / 12 |  |
| `css/css-flexbox/parsing/flex-basis-fit-content-function.html` | 3 / 17 |  |
| `css/css-flexbox/parsing/flex-basis-invalid.html` | 0 / 7 |  |
| `css/css-flexbox/parsing/flex-basis-stretch-function.html` | 3 / 17 |  |
| `css/css-flexbox/parsing/flex-computed.html` | 0 / 41 |  |
| `css/css-flexbox/parsing/flex-direction-invalid.html` | 0 / 2 |  |
| `css/css-flexbox/parsing/flex-flow-computed.html` | 0 / 2 |  |
| `css/css-flexbox/parsing/flex-flow-invalid.html` | 0 / 2 |  |
| `css/css-flexbox/parsing/flex-flow-shorthand.html` | 0 / 6 |  |
| `css/css-flexbox/parsing/flex-flow-valid.html` | 1 / 7 |  |
| `css/css-flexbox/parsing/flex-grow-invalid.html` | 0 / 4 |  |
| `css/css-flexbox/parsing/flex-grow-valid.html` | 1 / 4 |  |
| `css/css-flexbox/parsing/flex-invalid.html` | 0 / 30 |  |
| `css/css-flexbox/parsing/flex-serialization-from-longhands.html` | 0 / 8 |  |
| `css/css-flexbox/parsing/flex-shorthand.html` | 0 / 68 |  |
| `css/css-flexbox/parsing/flex-shrink-invalid.html` | 0 / 4 |  |
| `css/css-flexbox/parsing/flex-shrink-valid.html` | 1 / 4 |  |
| `css/css-flexbox/parsing/flex-valid.html` | 6 / 43 |  |
| `css/css-flexbox/parsing/flex-wrap-invalid.html` | 0 / 2 |  |
| `css/css-flexbox/parsing/order-computed.html` | 6 / 7 |  |
| `css/css-flexbox/parsing/order-invalid.html` | 0 / 3 |  |
| `css/css-flexbox/parsing/webkit-aliases.html` | 0 / 12 |  |
| `css/css-flexbox/percentage-heights-000.html` | 3 / 6 |  |
| `css/css-flexbox/percentage-heights-001.html` | 5 / 13 |  |
| `css/css-flexbox/percentage-heights-003.html` | 3 / 7 |  |
| `css/css-flexbox/percentage-heights-012.html` | 9 / 10 |  |
| `css/css-flexbox/percentage-heights-013.html` | 0 / 4 |  |
| `css/css-flexbox/percentage-size-quirks-002.html` | 0 / 2 |  |
| `css/css-flexbox/percentage-size-quirks-004.html` | 2 / 4 |  |
| `css/css-flexbox/position-relative-percentage-top-001.html` | 0 / 1 |  |
| `css/css-flexbox/position-relative-percentage-top-004.html` | 8 / 9 |  |
| `css/css-flexbox/position-relative-percentage-top-005.html` | 7 / 8 |  |
| `css/css-flexbox/position-relative-stretch-height-001.html` | 2 / 4 |  |
| `css/css-flexbox/relayout-image-load.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-flexbox/select-as-flex-item-child-with-overflow.html` | 0 / 1 |  |
| `css/css-flexbox/text-as-flexitem-size-001.html` | 13 / 18 |  |
| `css/css-grid/abspos/absolute-positioning-grid-container-containing-block-001.html` | 0 / 10 |  |
| `css/css-grid/abspos/absolute-positioning-grid-container-parent-001.html` | 0 / 12 |  |
| `css/css-grid/abspos/empty-grid-001.html` | 8 / 9 |  |
| `css/css-grid/abspos/grid-positioned-items-and-autofit-tracks-001.html` | 0 / 1 |  |
| `css/css-grid/abspos/grid-positioned-items-and-autofit-tracks-002.html` | 0 / 1 |  |
| `css/css-grid/abspos/grid-positioned-items-and-autofit-tracks-003.html` | 0 / 1 |  |
| `css/css-grid/abspos/grid-positioned-items-and-autofit-tracks-004.html` | 0 / 1 |  |
| `css/css-grid/abspos/grid-positioned-items-and-autofit-tracks-005.html` | 0 / 1 |  |
| `css/css-grid/abspos/grid-positioned-items-and-autofit-tracks-006.html` | 0 / 1 |  |
| `css/css-grid/abspos/grid-positioned-items-and-autofit-tracks-007.html` | 0 / 1 |  |
| `css/css-grid/abspos/grid-positioned-items-content-alignment-001.html` | 12 / 60 |  |
| `css/css-grid/abspos/grid-positioned-items-content-alignment-rtl-001.html` | 12 / 60 |  |
| `css/css-grid/abspos/grid-positioned-items-gaps-001.html` | 3 / 44 |  |
| `css/css-grid/abspos/grid-positioned-items-gaps-002-rtl.html` | 0 / 2 |  |
| `css/css-grid/abspos/grid-positioned-items-gaps-002.html` | 0 / 2 |  |
| `css/css-grid/abspos/grid-positioned-items-gaps-rtl-001.html` | 3 / 44 |  |
| `css/css-grid/abspos/grid-positioned-items-implicit-grid-001.html` | 0 / 4 |  |
| `css/css-grid/abspos/grid-positioned-items-implicit-grid-line-001.html` | 0 / 4 |  |
| `css/css-grid/abspos/grid-positioned-items-padding-001.html` | 0 / 12 |  |
| `css/css-grid/abspos/grid-positioned-items-unknown-named-grid-line-001.html` | 0 / 2 |  |
| `css/css-grid/abspos/grid-positioned-items-within-grid-implicit-track-001.html` | 0 / 16 |  |
| `css/css-grid/abspos/grid-sizing-positioned-items-001.html` | 0 / 8 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-001.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-002.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-003.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-004.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-005.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-006.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-007.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-008.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-009.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-010.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-011.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-012.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-013.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-014.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-015.html` | 0 / 100 |  |
| `css/css-grid/abspos/orthogonal-positioned-grid-descendants-016.html` | 1 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-002.html` | 40 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-003.html` | 40 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-004.html` | 40 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-005.html` | 40 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-006.html` | 16 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-007.html` | 10 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-008.html` | 16 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-009.html` | 16 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-010.html` | 10 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-011.html` | 16 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-012.html` | 4 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-013.html` | 4 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-014.html` | 4 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-015.html` | 4 / 100 |  |
| `css/css-grid/abspos/positioned-grid-descendants-016.html` | 1 / 100 |  |
| `css/css-grid/alignment/grid-align-baseline-001.html` | 0 / 6 |  |
| `css/css-grid/alignment/grid-align-baseline-002.html` | 0 / 6 |  |
| `css/css-grid/alignment/grid-align-baseline-003.html` | 0 / 3 |  |
| `css/css-grid/alignment/grid-align-baseline-004.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-align-baseline-fieldset-001.html` | 2 / 4 |  |
| `css/css-grid/alignment/grid-align-baseline-fieldset-002.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-align-baseline-fieldset-003.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-align-baseline-flex-001.html` | 24 / 48 |  |
| `css/css-grid/alignment/grid-align-baseline-flex-002.html` | 0 / 48 |  |
| `css/css-grid/alignment/grid-align-baseline-flex-003.html` | 8 / 16 |  |
| `css/css-grid/alignment/grid-align-baseline-flex-004.html` | 0 / 16 |  |
| `css/css-grid/alignment/grid-align-baseline-grid-001.html` | 6 / 12 |  |
| `css/css-grid/alignment/grid-align-baseline-grid-002.html` | 0 / 12 |  |
| `css/css-grid/alignment/grid-align-baseline-grid-003.html` | 0 / 12 |  |
| `css/css-grid/alignment/grid-align-baseline-line-clamp-001.tentative.html` | 13 / 26 |  |
| `css/css-grid/alignment/grid-align-baseline-line-clamp-002.tentative.html` | 0 / 24 |  |
| `css/css-grid/alignment/grid-align-baseline-line-clamp-003.tentative.html` | 0 / 24 |  |
| `css/css-grid/alignment/grid-align-baseline-multicol-001.html` | 6 / 12 |  |
| `css/css-grid/alignment/grid-align-baseline-multicol-002.html` | 0 / 12 |  |
| `css/css-grid/alignment/grid-align-baseline-multicol-003.html` | 0 / 12 |  |
| `css/css-grid/alignment/grid-align-baseline-nested-intrinsic-sizing-001.html` | 0 / 3 |  |
| `css/css-grid/alignment/grid-align-baseline-overflow-001.html` | 6 / 12 |  |
| `css/css-grid/alignment/grid-align-baseline-overflow-002.html` | 2 / 12 |  |
| `css/css-grid/alignment/grid-align-baseline-overflow-003.html` | 2 / 12 |  |
| `css/css-grid/alignment/grid-align-baseline-single-item-001.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-align-baseline-table-001.html` | 4 / 8 |  |
| `css/css-grid/alignment/grid-align-baseline-table-002.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-align-baseline-table-003.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-align-baseline-vertical-mixed.html` | 1 / 11 |  |
| `css/css-grid/alignment/grid-align-baseline-vertical.html` | 1 / 11 |  |
| `css/css-grid/alignment/grid-align-baseline.html` | 2 / 9 |  |
| `css/css-grid/alignment/grid-align-content-distribution-vertical-lr.html` | 0 / 24 |  |
| `css/css-grid/alignment/grid-align-content-distribution-vertical-rl.html` | 0 / 24 |  |
| `css/css-grid/alignment/grid-align-content-distribution.html` | 12 / 24 |  |
| `css/css-grid/alignment/grid-align-content-vertical-lr.html` | 0 / 6 |  |
| `css/css-grid/alignment/grid-align-content-vertical-rl.html` | 0 / 6 |  |
| `css/css-grid/alignment/grid-align-content.html` | 7 / 13 |  |
| `css/css-grid/alignment/grid-align-justify-margin-border-padding-vertical-lr.html` | 0 / 18 |  |
| `css/css-grid/alignment/grid-align-justify-margin-border-padding-vertical-rl.html` | 0 / 18 |  |
| `css/css-grid/alignment/grid-align-justify-margin-border-padding.html` | 7 / 18 |  |
| `css/css-grid/alignment/grid-align-justify-overflow.html` | 2 / 8 |  |
| `css/css-grid/alignment/grid-align-justify-stretch-with-orthogonal-flows.html` | 0 / 8 |  |
| `css/css-grid/alignment/grid-align-justify-stretch.html` | 11 / 16 |  |
| `css/css-grid/alignment/grid-align-stretching-replaced-items.html` | 5 / 6 |  |
| `css/css-grid/alignment/grid-align.html` | 6 / 16 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-011.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-012.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-013.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-014.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-017.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-018.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-025.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-026.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-027.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-028.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-029.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-030.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-031.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-032.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-035.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-implies-size-change-036.html` | 1 / 2 |  |
| `css/css-grid/alignment/grid-alignment-style-changes-001.html` | 3 / 6 |  |
| `css/css-grid/alignment/grid-alignment-style-changes-002.html` | 3 / 6 |  |
| `css/css-grid/alignment/grid-alignment-style-changes-003.html` | 1 / 6 |  |
| `css/css-grid/alignment/grid-alignment-style-changes-004.html` | 1 / 6 |  |
| `css/css-grid/alignment/grid-alignment-style-changes-005.html` | 3 / 6 |  |
| `css/css-grid/alignment/grid-alignment-style-changes-006.html` | 3 / 6 |  |
| `css/css-grid/alignment/grid-alignment-style-changes-007.html` | 3 / 6 |  |
| `css/css-grid/alignment/grid-alignment-style-changes-008.html` | 3 / 6 |  |
| `css/css-grid/alignment/grid-baseline-004.html` | 0 / 18 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-001.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-002.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-003.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-004.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-005.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-006.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-007.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-008.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-009.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-010.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-011.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-012.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-013.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-014.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-015.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-016.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-positioned-items-017.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-alignment-sticky-positioned-items-002.html` | 0 / 2 |  |
| `css/css-grid/alignment/grid-column-axis-self-baseline-synthesized-001.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-column-axis-self-baseline-synthesized-002.html` | 0 / 3 |  |
| `css/css-grid/alignment/grid-column-axis-self-baseline-synthesized-003.html` | 0 / 3 |  |
| `css/css-grid/alignment/grid-column-axis-self-baseline-synthesized-004.html` | 0 / 3 |  |
| `css/css-grid/alignment/grid-column-axis-self-baseline-synthesized-005.html` | 0 / 2 |  |
| `css/css-grid/alignment/grid-container-baseline-001.html` | 0 / 11 |  |
| `css/css-grid/alignment/grid-container-baseline-first-item-in-grid-order.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-content-alignment-and-self-alignment-001.html` | 12 / 24 |  |
| `css/css-grid/alignment/grid-content-alignment-and-self-alignment-002.html` | 16 / 32 |  |
| `css/css-grid/alignment/grid-content-alignment-overflow-001.html` | 4 / 14 |  |
| `css/css-grid/alignment/grid-content-alignment-overflow-002.html` | 3 / 14 |  |
| `css/css-grid/alignment/grid-content-alignment-second-pass-001.html` | 2 / 8 |  |
| `css/css-grid/alignment/grid-content-alignment-second-pass-002.html` | 0 / 8 |  |
| `css/css-grid/alignment/grid-content-alignment-with-abspos-001.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-content-alignment-with-span-001.html` | 4 / 8 |  |
| `css/css-grid/alignment/grid-content-alignment-with-span-vertical-lr-001.html` | 0 / 8 |  |
| `css/css-grid/alignment/grid-content-alignment-with-span-vertical-rl-001.html` | 0 / 8 |  |
| `css/css-grid/alignment/grid-gutters-and-alignment.html` | 11 / 25 |  |
| `css/css-grid/alignment/grid-item-alignment-with-orthogonal-flows-vertical-lr.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-item-alignment-with-orthogonal-flows-vertical-rl.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-item-alignment-with-orthogonal-flows.html` | 1 / 7 |  |
| `css/css-grid/alignment/grid-item-auto-margins-alignment-vertical-lr.html` | 0 / 8 |  |
| `css/css-grid/alignment/grid-item-auto-margins-alignment-vertical-rl.html` | 0 / 8 |  |
| `css/css-grid/alignment/grid-item-auto-margins-alignment.html` | 4 / 8 |  |
| `css/css-grid/alignment/grid-item-auto-margins-and-stretch-001.html` | 1 / 6 |  |
| `css/css-grid/alignment/grid-item-stretch-margin-border-padding-001.html` | 6 / 12 |  |
| `css/css-grid/alignment/grid-item-stretch-margin-border-padding-vertical-lr-001.html` | 0 / 12 |  |
| `css/css-grid/alignment/grid-item-stretch-margin-border-padding-vertical-rl-001.html` | 0 / 12 |  |
| `css/css-grid/alignment/grid-justify-baseline-002.html` | 1 / 6 |  |
| `css/css-grid/alignment/grid-justify-baseline-003.html` | 0 / 3 |  |
| `css/css-grid/alignment/grid-justify-baseline-004.html` | 0 / 3 |  |
| `css/css-grid/alignment/grid-justify-baseline-005.html` | 2 / 4 |  |
| `css/css-grid/alignment/grid-justify-content-001.html` | 8 / 13 |  |
| `css/css-grid/alignment/grid-justify-content-distribution-001.html` | 12 / 24 |  |
| `css/css-grid/alignment/grid-justify-content-distribution-vertical-lr-001.html` | 0 / 24 |  |
| `css/css-grid/alignment/grid-justify-content-distribution-vertical-rl-001.html` | 0 / 24 |  |
| `css/css-grid/alignment/grid-justify-content-vertical-lr-001.html` | 0 / 10 |  |
| `css/css-grid/alignment/grid-justify-content-vertical-rl-001.html` | 0 / 10 |  |
| `css/css-grid/alignment/grid-justify-self-cell-001.html` | 2 / 10 |  |
| `css/css-grid/alignment/grid-place-content-001.html` | 18 / 20 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-001.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-002.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-003.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-004.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-005.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-006.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-007.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-008.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-009.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-010.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-011.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-012.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-013.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-014.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-015.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-016.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-positioned-items-017.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-alignment-sticky-positioned-items-002.html` | 0 / 2 |  |
| `css/css-grid/alignment/grid-row-axis-self-baseline-synthesized-001.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-self-baseline-synthesized-002.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-self-baseline-synthesized-003.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-self-baseline-synthesized-004.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-row-axis-self-baseline-synthesized-005.html` | 0 / 2 |  |
| `css/css-grid/alignment/grid-self-alignment-non-static-positioned-items-001.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-non-static-positioned-items-002.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-non-static-positioned-items-003.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-non-static-positioned-items-004.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-non-static-positioned-items-005.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-non-static-positioned-items-006.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-non-static-positioned-items-007.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-non-static-positioned-items-008.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-non-static-positioned-items-009.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-non-static-positioned-items-010.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-non-static-positioned-items-011.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-non-static-positioned-items-012.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-001.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-002.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-003.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-004.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-005.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-006.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-007.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-008.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-009.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-010.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-011.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-012.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-013.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-014.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-015.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-positioned-items-with-margin-border-padding-016.html` | 0 / 4 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-005.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-006.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-007.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-008.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-013.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-014.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-015.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-016.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-001.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-002.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-003.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-004.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-005.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-006.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-007.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-008.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-009.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-010.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-011.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-012.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-013.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-014.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-015.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-lr-016.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-001.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-002.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-003.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-004.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-005.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-006.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-007.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-008.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-009.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-010.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-011.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-012.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-013.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-014.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-015.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-stretch-vertical-rl-016.html` | 0 / 1 |  |
| `css/css-grid/alignment/grid-self-alignment-unsafe-overflow-001.html` | 8 / 10 |  |
| `css/css-grid/alignment/grid-self-alignment.html` | 24 / 72 |  |
| `css/css-grid/alignment/grid-self-baseline-not-applied-if-sizing-cyclic-dependency-001.html` | 8 / 12 |  |
| `css/css-grid/alignment/grid-self-baseline-not-applied-if-sizing-cyclic-dependency-002.html` | 0 / 24 |  |
| `css/css-grid/alignment/grid-self-baseline-not-applied-if-sizing-cyclic-dependency-003.html` | 0 / 6 |  |
| `css/css-grid/alignment/self-baseline/grid-self-baseline-two-dimensional.html` | 0 / 12 |  |
| `css/css-grid/animation/grid-no-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-grid/animation/grid-template-columns-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-grid/animation/grid-template-columns-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-grid/animation/grid-template-columns-neutral-keyframe-001.html` | 0 / 1 |  |
| `css/css-grid/animation/grid-template-columns-neutral-keyframe-002.html` | 0 / 1 |  |
| `css/css-grid/animation/grid-template-columns-neutral-keyframe-003.html` | 0 / 1 |  |
| `css/css-grid/animation/grid-template-columns-neutral-keyframe-004.html` | 0 / 1 |  |
| `css/css-grid/animation/grid-template-rows-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-grid/animation/grid-template-rows-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-grid/animation/grid-template-rows-neutral-keyframe-001.html` | 0 / 1 |  |
| `css/css-grid/animation/grid-template-rows-neutral-keyframe-002.html` | 0 / 1 |  |
| `css/css-grid/animation/grid-template-rows-neutral-keyframe-003.html` | 0 / 1 |  |
| `css/css-grid/animation/grid-template-rows-neutral-keyframe-004.html` | 0 / 1 |  |
| `css/css-grid/computed-grid-column.html` | 0 / 1 |  |
| `css/css-grid/grid-definition/flex-content-resolution-columns-002.html` | 8 / 11 |  |
| `css/css-grid/grid-definition/grid-auto-fill-columns-001.html` | 17 / 33 |  |
| `css/css-grid/grid-definition/grid-auto-fill-rows-001.html` | 17 / 35 |  |
| `css/css-grid/grid-definition/grid-auto-fit-columns-001.html` | 16 / 35 |  |
| `css/css-grid/grid-definition/grid-auto-fit-rows-001.html` | 16 / 33 |  |
| `css/css-grid/grid-definition/grid-auto-repeat-intrinsic-001.html` | 0 / 8 |  |
| `css/css-grid/grid-definition/grid-auto-repeat-max-size-001.tentative.html` | 3 / 20 |  |
| `css/css-grid/grid-definition/grid-auto-repeat-max-size-002.html` | 1 / 4 |  |
| `css/css-grid/grid-definition/grid-auto-repeat-min-max-size-001.html` | 1 / 4 |  |
| `css/css-grid/grid-definition/grid-auto-repeat-min-size-001.html` | 0 / 12 |  |
| `css/css-grid/grid-definition/grid-auto-repeat-min-size-002.html` | 0 / 4 |  |
| `css/css-grid/grid-definition/grid-auto-repeat-min-size-004.html` | 0 / 1 |  |
| `css/css-grid/grid-definition/grid-auto-repeat-rows-dynamic-height-001.html` | 1 / 3 |  |
| `css/css-grid/grid-definition/grid-change-fit-content-argument-001.html` | 6 / 8 |  |
| `css/css-grid/grid-definition/grid-change-intrinsic-size-with-auto-repeat-tracks-001.html` | 0 / 8 |  |
| `css/css-grid/grid-definition/grid-inline-auto-repeat-001.html` | 5 / 12 |  |
| `css/css-grid/grid-definition/grid-inline-support-flexible-lengths-001.html` | 58 / 62 |  |
| `css/css-grid/grid-definition/grid-inline-support-grid-template-areas-001.html` | 0 / 45 |  |
| `css/css-grid/grid-definition/grid-inline-support-named-grid-lines-001.html` | 40 / 80 |  |
| `css/css-grid/grid-definition/grid-inline-support-repeat-001.html` | 26 / 40 |  |
| `css/css-grid/grid-definition/grid-inline-template-columns-rows-resolved-values-001.tentative.html` | 40 / 76 |  |
| `css/css-grid/grid-definition/grid-limits-001.html` | 0 / 2 |  |
| `css/css-grid/grid-definition/grid-minimum-contribution-with-percentages.html` | 8 / 16 |  |
| `css/css-grid/grid-definition/grid-percentage-auto-rows-indefinite-height-003.html` | 0 / 4 |  |
| `css/css-grid/grid-definition/grid-percentage-max-size-flex-rows-001.html` | 1 / 4 |  |
| `css/css-grid/grid-definition/grid-percentage-max-size-flex-rows-002.html` | 1 / 4 |  |
| `css/css-grid/grid-definition/grid-percentage-rows-indefinite-height-001.html` | 16 / 120 |  |
| `css/css-grid/grid-definition/grid-percentage-rows-indefinite-height-002.html` | 0 / 4 |  |
| `css/css-grid/grid-definition/grid-shorthand-001.html` | 0 / 2 |  |
| `css/css-grid/grid-definition/grid-support-flexible-lengths-001.html` | 58 / 62 |  |
| `css/css-grid/grid-definition/grid-support-grid-template-areas-001.html` | 0 / 45 |  |
| `css/css-grid/grid-definition/grid-support-named-grid-lines-001.html` | 40 / 80 |  |
| `css/css-grid/grid-definition/grid-support-repeat-001.html` | 26 / 40 |  |
| `css/css-grid/grid-definition/grid-support-repeat-002.html` | 13 / 20 |  |
| `css/css-grid/grid-definition/grid-template-columns-rows-changes-001.html` | 14 / 21 |  |
| `css/css-grid/grid-definition/grid-template-columns-rows-resolved-values-001.tentative.html` | 40 / 76 |  |
| `css/css-grid/grid-important.html` | 0 / 1 |  |
| `css/css-grid/grid-items/grid-automatic-minimum-intrinsic-aspect-ratio-001.html` | 10 / 14 |  |
| `css/css-grid/grid-items/grid-item-children-percentage-resolution-001.html` | 12 / 14 |  |
| `css/css-grid/grid-items/grid-item-min-auto-size-001.html` | 2 / 4 |  |
| `css/css-grid/grid-items/grid-item-min-contribution-behaves-as-auto-001.html` | 0 / 2 |  |
| `css/css-grid/grid-items/grid-item-min-height-border-box-001.html` | 12 / 14 |  |
| `css/css-grid/grid-items/grid-item-min-width-margin-box-001.html` | 8 / 14 |  |
| `css/css-grid/grid-items/grid-item-minimum-size-single-axis-scroll-container.html` | 2 / 4 |  |
| `css/css-grid/grid-items/grid-item-percentage-margins-computed-style-001.html` | 0 / 2 |  |
| `css/css-grid/grid-items/grid-item-percentage-resolution-writing-modes-001.html` | 3 / 4 |  |
| `css/css-grid/grid-items/grid-item-percentage-resolution-writing-modes-quirks-001.html` | 3 / 4 |  |
| `css/css-grid/grid-items/grid-items-minimum-width-vertical-lr-001.html` | 0 / 44 |  |
| `css/css-grid/grid-items/grid-items-minimum-width-vertical-lr-002.html` | 0 / 44 |  |
| `css/css-grid/grid-items/grid-items-minimum-width-vertical-rl-001.html` | 0 / 44 |  |
| `css/css-grid/grid-items/grid-items-minimum-width-vertical-rl-002.html` | 0 / 44 |  |
| `css/css-grid/grid-items/grid-items-percentage-margins-001.html` | 0 / 8 |  |
| `css/css-grid/grid-items/grid-items-percentage-margins-002.html` | 0 / 8 |  |
| `css/css-grid/grid-items/grid-items-percentage-margins-vertical-lr-001.html` | 0 / 8 |  |
| `css/css-grid/grid-items/grid-items-percentage-margins-vertical-lr-002.html` | 0 / 8 |  |
| `css/css-grid/grid-items/grid-items-percentage-margins-vertical-rl-001.html` | 0 / 8 |  |
| `css/css-grid/grid-items/grid-items-percentage-margins-vertical-rl-002.html` | 0 / 8 |  |
| `css/css-grid/grid-items/grid-items-percentage-paddings-001.html` | 0 / 8 |  |
| `css/css-grid/grid-items/grid-items-percentage-paddings-002.html` | 0 / 8 |  |
| `css/css-grid/grid-items/grid-items-percentage-paddings-015.html` | 0 / 1 |  |
| `css/css-grid/grid-items/grid-items-percentage-paddings-margins-track-change-001.html` | 0 / 1 |  |
| `css/css-grid/grid-items/grid-items-percentage-paddings-margins-writing-modes-001.html` | 0 / 4 |  |
| `css/css-grid/grid-items/grid-items-percentage-paddings-vertical-lr-001.html` | 0 / 8 |  |
| `css/css-grid/grid-items/grid-items-percentage-paddings-vertical-lr-002.html` | 0 / 8 |  |
| `css/css-grid/grid-items/grid-items-percentage-paddings-vertical-rl-001.html` | 0 / 8 |  |
| `css/css-grid/grid-items/grid-items-percentage-paddings-vertical-rl-002.html` | 0 / 8 |  |
| `css/css-grid/grid-items/grid-items-relative-offsets-001.html` | 1 / 6 |  |
| `css/css-grid/grid-items/grid-items-relative-offsets-002.html` | 0 / 6 |  |
| `css/css-grid/grid-items/grid-minimum-size-grid-items-021.html` | 72 / 144 |  |
| `css/css-grid/grid-items/grid-minimum-size-grid-items-022.html` | 27 / 45 |  |
| `css/css-grid/grid-items/grid-minimum-size-grid-items-023.html` | 40 / 60 |  |
| `css/css-grid/grid-items/grid-minimum-size-grid-items-024.html` | 13 / 45 |  |
| `css/css-grid/grid-items/grid-minimum-size-grid-items-025.html` | 26 / 60 |  |
| `css/css-grid/grid-lanes/animation/fit-tolerance-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-grid/grid-lanes/animation/grid-template-columns-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-grid/grid-lanes/animation/grid-template-rows-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-grid/grid-lanes/grid-lanes-grid-template-columns-computed-withcontent.html` | 0 / 29 |  |
| `css/css-grid/grid-lanes/intrinsic-sizing/grid-lanes-contain-intrinsic-size-009.html` | 0 / 7 |  |
| `css/css-grid/grid-lanes/invalidation/grid-lanes-add-child-dynamic-change.html` | 0 / 2 |  |
| `css/css-grid/grid-lanes/invalidation/grid-lanes-change-intrinsic-size-with-auto-repeat-tracks-001.html` | 0 / 3 |  |
| `css/css-grid/grid-lanes/invalidation/grid-lanes-column-tracks-recompute-child-positions-001.html` | 0 / 3 |  |
| `css/css-grid/grid-lanes/invalidation/grid-lanes-direction-dynamic-change-002.tentative.html` | 0 / 3 |  |
| `css/css-grid/grid-lanes/invalidation/grid-lanes-direction-dynamic-change-003.tentative.html` | 0 / 3 |  |
| `css/css-grid/grid-lanes/invalidation/grid-lanes-grid-template-columns-changes-001.html` | 1 / 12 |  |
| `css/css-grid/grid-lanes/invalidation/grid-lanes-grid-template-rows-changes-001.html` | 1 / 12 |  |
| `css/css-grid/grid-lanes/invalidation/grid-lanes-remove-child-dynamic-change.html` | 0 / 2 |  |
| `css/css-grid/grid-lanes/invalidation/grid-lanes-row-tracks-recompute-child-positions-001.html` | 0 / 3 |  |
| `css/css-grid/grid-lanes/items/column-automatic-minimum-for-auto.html` | 0 / 4 |  |
| `css/css-grid/grid-lanes/items/column-fit-content-percentage.html` | 0 / 20 |  |
| `css/css-grid/grid-lanes/items/column-flex-track-intrinsic-sizes.html` | 0 / 102 |  |
| `css/css-grid/grid-lanes/items/column-intrinsic-track-sizes.html` | 0 / 31 |  |
| `css/css-grid/grid-lanes/items/column-item-percentage-sizes-001.html` | 0 / 49 |  |
| `css/css-grid/grid-lanes/items/column-item-percentage-sizes-002.html` | 0 / 49 |  |
| `css/css-grid/grid-lanes/items/column-item-percentage-sizes-003.html` | 0 / 49 |  |
| `css/css-grid/grid-lanes/items/column-minimum-contribution-baseline-shim-vertical-lr.html` | 0 / 6 |  |
| `css/css-grid/grid-lanes/items/column-minimum-contribution-baseline-shim-vertical-rl.html` | 0 / 6 |  |
| `css/css-grid/grid-lanes/items/column-minimum-contribution-with-percentages.html` | 0 / 8 |  |
| `css/css-grid/grid-lanes/items/column-minimum-size-grid-items-002.html` | 0 / 45 |  |
| `css/css-grid/grid-lanes/items/column-minimum-size-grid-items-003.html` | 0 / 45 |  |
| `css/css-grid/grid-lanes/items/row-automatic-minimum-for-auto.html` | 0 / 4 |  |
| `css/css-grid/grid-lanes/items/row-flex-track-intrinsic-sizes.html` | 0 / 102 |  |
| `css/css-grid/grid-lanes/items/row-intrinsic-track-sizes.html` | 0 / 31 |  |
| `css/css-grid/grid-lanes/items/row-minimum-contribution-baseline-shim.html` | 0 / 6 |  |
| `css/css-grid/grid-lanes/items/row-minimum-contribution-with-percentages.html` | 0 / 8 |  |
| `css/css-grid/grid-lanes/items/row-minimum-size-grid-items-002.html` | 0 / 60 |  |
| `css/css-grid/grid-lanes/items/row-minimum-size-grid-items-003.html` | 0 / 60 |  |
| `css/css-grid/grid-lanes/overflow/grid-lanes-scrollable-overflow-001.html` | 2 / 6 |  |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid-lanes/track-sizing/row-subgrid-with-scrollbar-002.html` | 0 / 2 |  |
| `css/css-grid/grid-lanes/subgrid/grid-lanes-subgridded-to-grid-lanes/track-sizing/row-subgrid-with-scrollbar-003.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/column-subgrid-placement-invalidation-001.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/row-subgrid-placement-invalidation-001.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/column-subgrid-auto-fill-006.html` | 0 / 21 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/column-subgrid-auto-fit-002.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/column-subgrid-auto-fit-003.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/column-subgrid-auto-repeat-auto-001.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/column-subgrid-auto-repeat-auto-002.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/column-subgrid-auto-repeat-auto-003.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/column-subgrid-auto-repeat-auto-004.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/row-subgrid-auto-fill-006.html` | 0 / 21 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/row-subgrid-auto-fit-002.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/row-subgrid-auto-fit-003.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/row-subgrid-auto-repeat-auto-001.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/row-subgrid-auto-repeat-auto-002.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/row-subgrid-auto-repeat-auto-003.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/subgrid/grid-subgridded-to-grid-lanes/track-sizing/row-subgrid-auto-repeat-auto-004.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/tentative/intrinsic-sizing/grid-lanes-baseline-alignment-affects-intrinsic-size-006.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/tentative/intrinsic-sizing/grid-lanes-baseline-alignment-affects-intrinsic-size-009.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/tentative/parsing/fit-tolerance-computed.html` | 0 / 7 |  |
| `css/css-grid/grid-lanes/tentative/parsing/fit-tolerance-invalid.html` | 0 / 12 |  |
| `css/css-grid/grid-lanes/tentative/parsing/fit-tolerance-valid.html` | 7 / 8 |  |
| `css/css-grid/grid-lanes/tentative/parsing/grid-lanes-direction-computed.html` | 0 / 11 |  |
| `css/css-grid/grid-lanes/tentative/parsing/grid-lanes-direction-invalid.html` | 0 / 13 |  |
| `css/css-grid/grid-lanes/tentative/parsing/grid-lanes-pack-computed.html` | 0 / 2 |  |
| `css/css-grid/grid-lanes/tentative/parsing/grid-lanes-pack-invalid.html` | 0 / 5 |  |
| `css/css-grid/grid-lanes/tentative/parsing/grid-lanes-shorthand-computed.html` | 0 / 14 |  |
| `css/css-grid/grid-lanes/tentative/parsing/grid-lanes-shorthand-invalid.html` | 0 / 21 |  |
| `css/css-grid/grid-lanes/tentative/parsing/grid-lanes-shorthand-serialization.html` | 0 / 15 |  |
| `css/css-grid/grid-lanes/tentative/parsing/grid-lanes-shorthand-valid.html` | 0 / 57 |  |
| `css/css-grid/grid-lanes/tentative/parsing/grid-subgridded-to-grid-lanes/grid-lanes-column-subgrid-computed.html` | 0 / 14 |  |
| `css/css-grid/grid-lanes/tentative/parsing/grid-subgridded-to-grid-lanes/grid-lanes-row-subgrid-computed.html` | 0 / 14 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/auto-fit-spanning-item-track-sizing-001.html` | 1 / 5 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/column-auto-repeat-008.html` | 0 / 12 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/column-auto-repeat-009.html` | 0 / 3 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/column-auto-repeat-010.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/column-auto-repeat-011.html` | 0 / 4 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/column-auto-repeat-012.html` | 0 / 4 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/column-auto-repeat-019.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/column-auto-repeat-020.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/column-auto-repeat-024.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/column-auto-repeat-025.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/column-auto-repeat-auto-009.html` | 0 / 8 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/column-auto-repeat-auto-010.html` | 0 / 4 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/column-auto-repeat-auto-015.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/column-auto-repeat-auto-016.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/column-auto-repeat-auto-020.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/column-auto-repeat-auto-021.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/column-auto-repeat-auto-027.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/row-auto-repeat-auto-009.html` | 0 / 8 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/row-auto-repeat-auto-010.html` | 0 / 4 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/row-auto-repeat-auto-015.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/row-auto-repeat-auto-016.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/row-auto-repeat-auto-020.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/intrinsic-auto-repeat/row-auto-repeat-auto-021.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/row-auto-repeat-007.html` | 0 / 12 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/row-auto-repeat-008.html` | 0 / 4 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/row-auto-repeat-009.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/row-auto-repeat-010.html` | 0 / 4 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/row-auto-repeat-011.html` | 0 / 4 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/row-auto-repeat-017.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/row-auto-repeat-018.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/row-auto-repeat-022.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/auto-repeat/row-auto-repeat-023.html` | 0 / 1 |  |
| `css/css-grid/grid-lanes/track-sizing/dynamic-grid-track-direction.tentative.html` | 0 / 1 |  |
| `css/css-grid/grid-layout-properties.html` | 35 / 140 |  |
| `css/css-grid/grid-model/grid-box-sizing-001.html` | 22 / 24 |  |
| `css/css-grid/grid-model/grid-computed-value-display-floated-items-001.html` | 2 / 6 |  |
| `css/css-grid/grid-model/grid-container-padding-border-size-001.html` | 3 / 6 |  |
| `css/css-grid/grid-model/grid-container-sizing-constraints-001.html` | 9 / 15 |  |
| `css/css-grid/grid-model/grid-gutters-and-flex-content-001.html` | 6 / 8 |  |
| `css/css-grid/grid-model/grid-gutters-and-tracks-001.html` | 16 / 17 |  |
| `css/css-grid/grid-model/grid-gutters-as-percentage-001.html` | 6 / 16 |  |
| `css/css-grid/grid-model/grid-item-accepts-first-letter-001.html` | 0 / 2 |  |
| `css/css-grid/grid-model/grid-item-accepts-first-line-001.html` | 0 / 2 |  |
| `css/css-grid/grid-model/grid-min-max-width-001.html` | 11 / 20 |  |
| `css/css-grid/grid-model/grid-scrollable-overflow-dynamic-transform-001.html` | 0 / 2 |  |
| `css/css-grid/grid-model/grid-support-display-001.html` | 3 / 6 |  |
| `css/css-grid/grid-template-columns-mixed-calc.html` | 9 / 11 |  |
| `css/css-grid/implicit-grids/grid-auto-columns-rows-auto-flow-resolution-001.html` | 10 / 12 |  |
| `css/css-grid/implicit-grids/grid-auto-columns-rows-resolution-001.html` | 2 / 3 |  |
| `css/css-grid/implicit-grids/grid-implicit-columns-auto-resolution-001.html` | 2 / 3 |  |
| `css/css-grid/implicit-grids/grid-implicit-tracks-before-explicit-001.html` | 21 / 31 |  |
| `css/css-grid/inheritance.html` | 2 / 20 |  |
| `css/css-grid/layout-algorithm/automatic-minimum-size-clamped-to-fixed-max-track-sizing-function.html` | 3 / 13 |  |
| `css/css-grid/layout-algorithm/baseline-alignment-affects-intrinsic-size-001.html` | 0 / 48 |  |
| `css/css-grid/layout-algorithm/baseline-alignment-affects-intrinsic-size-002.html` | 0 / 48 |  |
| `css/css-grid/layout-algorithm/baseline-alignment-affects-intrinsic-size-003.html` | 0 / 24 |  |
| `css/css-grid/layout-algorithm/baseline-alignment-affects-intrinsic-size-004.html` | 0 / 24 |  |
| `css/css-grid/layout-algorithm/baseline-alignment-affects-intrinsic-size-005.html` | 0 / 24 |  |
| `css/css-grid/layout-algorithm/baseline-alignment-affects-intrinsic-size-006.html` | 0 / 24 |  |
| `css/css-grid/layout-algorithm/flex-and-intrinsic-sizes-001.html` | 5 / 8 |  |
| `css/css-grid/layout-algorithm/flex-sizing-columns-min-max-width-001.html` | 11 / 12 |  |
| `css/css-grid/layout-algorithm/flex-sizing-rows-min-max-height-001.html` | 8 / 12 |  |
| `css/css-grid/layout-algorithm/flex-sizing-rows-min-max-height-002.html` | 4 / 14 |  |
| `css/css-grid/layout-algorithm/flex-sizing-rows-min-max-height-border-box-001.html` | 2 / 6 |  |
| `css/css-grid/layout-algorithm/grid-auto-columns-content-resolution-001.html` | 2 / 3 |  |
| `css/css-grid/layout-algorithm/grid-automatic-minimum-for-auto-columns-001.html` | 2 / 4 |  |
| `css/css-grid/layout-algorithm/grid-automatic-minimum-for-auto-rows-001.html` | 3 / 4 |  |
| `css/css-grid/layout-algorithm/grid-container-percentage-001.html` | 17 / 20 |  |
| `css/css-grid/layout-algorithm/grid-container-percentage-002.html` | 9 / 24 |  |
| `css/css-grid/layout-algorithm/grid-content-distribution-must-account-for-track-sizing-002.html` | 0 / 1 |  |
| `css/css-grid/layout-algorithm/grid-flex-track-intrinsic-sizes-002.html` | 1 / 5 |  |
| `css/css-grid/layout-algorithm/grid-flex-track-intrinsic-sizes-003.html` | 86 / 102 |  |
| `css/css-grid/layout-algorithm/grid-flex-tracks-item-with-border-001.html` | 1 / 3 |  |
| `css/css-grid/layout-algorithm/grid-intrinsic-size-with-orthogonal-items.html` | 0 / 7 |  |
| `css/css-grid/layout-algorithm/grid-intrinsic-track-sizes-001.html` | 30 / 31 |  |
| `css/css-grid/layout-algorithm/grid-intrinsic-width-minmax-tracks-001.html` | 19 / 35 |  |
| `css/css-grid/layout-algorithm/grid-item-margin-auto-columns-rows-vertical-lr-001.html` | 0 / 4 |  |
| `css/css-grid/layout-algorithm/grid-item-margin-auto-columns-rows-vertical-lr-002.html` | 0 / 2 |  |
| `css/css-grid/layout-algorithm/grid-item-margin-auto-columns-rows-vertical-rl-001.html` | 0 / 4 |  |
| `css/css-grid/layout-algorithm/grid-item-margin-auto-columns-rows-vertical-rl-002.html` | 0 / 2 |  |
| `css/css-grid/layout-algorithm/grid-item-positioning-orthogonal-flows-001.html` | 0 / 4 |  |
| `css/css-grid/layout-algorithm/grid-item-sizing-orthogonal-flows-001.html` | 1 / 4 |  |
| `css/css-grid/layout-algorithm/grid-item-stale-block-size-001.html` | 0 / 1 |  |
| `css/css-grid/layout-algorithm/grid-minimum-contribution-baseline-shim-vertical-lr.html` | 0 / 6 |  |
| `css/css-grid/layout-algorithm/grid-minimum-contribution-baseline-shim-vertical-rl.html` | 0 / 6 |  |
| `css/css-grid/layout-algorithm/grid-minimum-contribution-baseline-shim.html` | 0 / 6 |  |
| `css/css-grid/layout-algorithm/grid-minmax-content-tracks-multiple-items-001.html` | 3 / 4 |  |
| `css/css-grid/layout-algorithm/grid-minmax-spanning-items-columns-001.html` | 12 / 26 |  |
| `css/css-grid/layout-algorithm/grid-percentage-of-indefinite-auto-track-size-001.html` | 2 / 6 |  |
| `css/css-grid/layout-algorithm/grid-percentage-of-indefinite-track-size-001.html` | 2 / 6 |  |
| `css/css-grid/layout-algorithm/grid-percentage-tracks-container-size-001.html` | 4 / 12 |  |
| `css/css-grid/layout-algorithm/grid-percentage-tracks-intrinsic-container-001.html` | 0 / 1 |  |
| `css/css-grid/layout-algorithm/grid-relayout-orthogonal-items-same-result-001.html` | 0 / 3 |  |
| `css/css-grid/layout-algorithm/grid-spanning-items-orthogonal-flows-001.html` | 0 / 6 |  |
| `css/css-grid/layout-algorithm/grid-spanning-items-unspanned-track-growth-limit-001.html` | 0 / 2 |  |
| `css/css-grid/layout-algorithm/grid-track-sizing-item-addition-001.html` | 22 / 63 |  |
| `css/css-grid/layout-algorithm/grid-track-sizing-item-removal-001.html` | 45 / 66 |  |
| `css/css-grid/parsing/grid-area-computed.html` | 0 / 35 |  |
| `css/css-grid/parsing/grid-area-invalid.html` | 0 / 25 |  |
| `css/css-grid/parsing/grid-area-shorthand.html` | 0 / 53 |  |
| `css/css-grid/parsing/grid-area-valid.html` | 29 / 60 |  |
| `css/css-grid/parsing/grid-auto-columns-computed.html` | 0 / 25 |  |
| `css/css-grid/parsing/grid-auto-columns-invalid.html` | 0 / 16 |  |
| `css/css-grid/parsing/grid-auto-columns-valid.html` | 29 / 30 |  |
| `css/css-grid/parsing/grid-auto-flow-computed.html` | 0 / 7 |  |
| `css/css-grid/parsing/grid-auto-flow-invalid.html` | 0 / 3 |  |
| `css/css-grid/parsing/grid-auto-flow-valid.html` | 4 / 7 |  |
| `css/css-grid/parsing/grid-auto-rows-computed.html` | 0 / 25 |  |
| `css/css-grid/parsing/grid-auto-rows-invalid.html` | 0 / 15 |  |
| `css/css-grid/parsing/grid-auto-rows-valid.html` | 29 / 30 |  |
| `css/css-grid/parsing/grid-column-invalid.html` | 0 / 31 |  |
| `css/css-grid/parsing/grid-column-shortest-serialization.html` | 0 / 16 |  |
| `css/css-grid/parsing/grid-column-shorthand.html` | 0 / 48 |  |
| `css/css-grid/parsing/grid-columns-rows-get-set-multiple.html` | 36 / 40 |  |
| `css/css-grid/parsing/grid-content-sized-columns-resolution.html` | 13 / 42 |  |
| `css/css-grid/parsing/grid-row-invalid.html` | 0 / 31 |  |
| `css/css-grid/parsing/grid-row-shortest-serialization.html` | 0 / 15 |  |
| `css/css-grid/parsing/grid-row-shorthand.html` | 0 / 48 |  |
| `css/css-grid/parsing/grid-shorthand-invalid.html` | 0 / 34 |  |
| `css/css-grid/parsing/grid-shorthand-serialization.html` | 51 / 141 |  |
| `css/css-grid/parsing/grid-shorthand-valid.html` | 32 / 49 |  |
| `css/css-grid/parsing/grid-shorthand.html` | 0 / 63 |  |
| `css/css-grid/parsing/grid-template-areas-computed.html` | 0 / 9 |  |
| `css/css-grid/parsing/grid-template-areas-invalid.html` | 0 / 11 |  |
| `css/css-grid/parsing/grid-template-areas-one-cell.html` | 2 / 6 |  |
| `css/css-grid/parsing/grid-template-areas-valid.html` | 6 / 9 |  |
| `css/css-grid/parsing/grid-template-columns-computed-implicit-track.html` | 5 / 24 |  |
| `css/css-grid/parsing/grid-template-columns-computed-nogrid.html` | 1 / 32 |  |
| `css/css-grid/parsing/grid-template-columns-computed-withcontent.html` | 21 / 30 |  |
| `css/css-grid/parsing/grid-template-columns-computed.html` | 5 / 25 |  |
| `css/css-grid/parsing/grid-template-columns-intrinsic-auto-repeat-computed-implicit-track.tentative.html` | 0 / 12 |  |
| `css/css-grid/parsing/grid-template-columns-intrinsic-auto-repeat-computed-withcontent.tentative.html` | 0 / 8 |  |
| `css/css-grid/parsing/grid-template-columns-intrinsic-auto-repeat-computed.tentative.html` | 0 / 12 |  |
| `css/css-grid/parsing/grid-template-columns-invalid.html` | 0 / 42 |  |
| `css/css-grid/parsing/grid-template-columns-valid.html` | 32 / 34 |  |
| `css/css-grid/parsing/grid-template-important.html` | 0 / 1 |  |
| `css/css-grid/parsing/grid-template-node-not-connected.html` | 0 / 1 |  |
| `css/css-grid/parsing/grid-template-repeat-auto-computed-withcontent-001.html` | 0 / 12 |  |
| `css/css-grid/parsing/grid-template-repeat-auto-computed-withcontent-002.html` | 0 / 17 |  |
| `css/css-grid/parsing/grid-template-rows-computed-implicit-track.html` | 5 / 24 |  |
| `css/css-grid/parsing/grid-template-rows-computed-nogrid.html` | 1 / 24 |  |
| `css/css-grid/parsing/grid-template-rows-computed-withcontent.html` | 21 / 27 |  |
| `css/css-grid/parsing/grid-template-rows-computed.html` | 5 / 24 |  |
| `css/css-grid/parsing/grid-template-rows-intrinsic-auto-repeat-computed-implicit-track.tentative.html` | 0 / 12 |  |
| `css/css-grid/parsing/grid-template-rows-intrinsic-auto-repeat-computed-withcontent.tentative.html` | 0 / 8 |  |
| `css/css-grid/parsing/grid-template-rows-intrinsic-auto-repeat-computed.tentative.html` | 0 / 12 |  |
| `css/css-grid/parsing/grid-template-rows-invalid.html` | 0 / 42 |  |
| `css/css-grid/parsing/grid-template-rows-valid.html` | 32 / 34 |  |
| `css/css-grid/parsing/grid-template-shorthand-areas-valid.html` | 0 / 6 |  |
| `css/css-grid/parsing/grid-template-shorthand-composition.html` | 4 / 11 |  |
| `css/css-grid/parsing/grid-template-shorthand-invalid.html` | 0 / 66 |  |
| `css/css-grid/parsing/grid-template-shorthand-valid.html` | 24 / 42 |  |
| `css/css-grid/parsing/grid-template-shorthand.html` | 0 / 28 |  |
| `css/css-grid/placement/grid-auto-flow-resolution-001.html` | 8 / 13 |  |
| `css/css-grid/placement/grid-auto-placement-automatic-span-001.html` | 12 / 16 |  |
| `css/css-grid/placement/grid-auto-placement-fixed-row-column-001.html` | 8 / 16 |  |
| `css/css-grid/placement/grid-auto-placement-item-addition-001.html` | 18 / 20 |  |
| `css/css-grid/placement/grid-auto-placement-item-removal-001.html` | 19 / 20 |  |
| `css/css-grid/placement/grid-container-change-named-grid-recompute-child-positions-001.html` | 0 / 4 |  |
| `css/css-grid/placement/grid-placement-dynamic-change-001.html` | 67 / 88 |  |
| `css/css-grid/placement/grid-placement-huge-negative-indexes-001.html` | 0 / 3 |  |
| `css/css-grid/placement/grid-placement-named-grid-area-resolution-001.html` | 1 / 2 |  |
| `css/css-grid/placement/grid-placement-named-lines-and-areas-001.html` | 13 / 22 |  |
| `css/css-grid/placement/grid-placement-negative-integer-explicit-grid-001.html` | 3 / 4 |  |
| `css/css-grid/placement/grid-placement-negative-position-resolution-001.html` | 14 / 16 |  |
| `css/css-grid/placement/grid-placement-unknown-named-area-001.html` | 0 / 4 |  |
| `css/css-grid/placement/grid-placement-unknown-named-grid-line-001.html` | 0 / 17 |  |
| `css/css-grid/subgrid/align-self-baseline-with-subgrid-mbp.html` | 1 / 2 |  |
| `css/css-grid/subgrid/alignment-in-subgridded-axes-001.html` | 0 / 16 |  |
| `css/css-grid/subgrid/grid-template-computed-invalid-subgrid.html` | 0 / 14 |  |
| `css/css-grid/subgrid/grid-template-computed-nogrid.html` | 0 / 50 |  |
| `css/css-grid/subgrid/grid-template-invalid.html` | 0 / 22 |  |
| `css/css-grid/subgrid/nested-grid-subgrid-resize.html` | 0 / 1 |  |
| `css/css-grid/subgrid/placement-implicit-area-line-name-suffix.html` | 0 / 1 |  |
| `css/css-grid/subgrid/placement-invalidation-001.html` | 0 / 1 |  |
| `css/css-grid/subgrid/sibling-nested-subgrids-overflow-hidden-contribution.html` | 0 / 1 |  |
| `css/css-grid/subgrid/subgrid-baseline-005.html` | 2 / 12 |  |
| `css/css-grid/subgrid/subgrid-baseline-006.html` | 0 / 12 |  |
| `css/css-grid/subgrid/subgrid-baseline-007.html` | 2 / 12 |  |
| `css/css-grid/subgrid/subgrid-baseline-008.html` | 0 / 12 |  |
| `css/css-grid/subgrid/subgrid-baseline-009.html` | 0 / 12 |  |
| `css/css-grid/subgrid/subgrid-baseline-010.html` | 0 / 2 |  |
| `css/css-grid/subgrid/subgrid-baseline-011.html` | 1 / 2 |  |
| `css/css-grid/subgrid/subgrid-baseline-016.html` | 2 / 6 |  |
| `css/css-grid/subgrid/subgrid-baseline-017.html` | 3 / 8 |  |
| `css/css-grid/subgrid/subgrid-baseline-018.html` | 2 / 6 |  |
| `css/css-grid/subgrid/subgrid-item-aspect-ratio-001.html` | 0 / 3 |  |
| `css/css-grid/subgrid/subgridded-axis-content-distribution-001.html` | 0 / 8 |  |
| `css/css-grid/table-grid-item-005.html` | 0 / 1 |  |
| `css/css-grid/test-plan/index.html` | 0 / 0 | the harness did not finish |
| `css/css-position/animations/bottom-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-position/animations/bottom-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-position/animations/left-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-position/animations/left-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-position/animations/position-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-position/animations/right-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-position/animations/right-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-position/animations/top-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-position/animations/top-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-position/backdrop-inherit-computed.html` | 2 / 4 |  |
| `css/css-position/backdrop-tree-abiding-slotted.html` | 0 / 1 |  |
| `css/css-position/backdrop-ua-style.html` | 0 / 1 |  |
| `css/css-position/out-of-flow-in-inline-content-intrinsic-size-001.html` | 12 / 17 |  |
| `css/css-position/overlay/animation/overlay-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-position/overlay/overlay-computed.html` | 0 / 6 |  |
| `css/css-position/overlay/overlay-invalid.html` | 0 / 6 |  |
| `css/css-position/overlay/overlay-transition-property.html` | 3 / 4 |  |
| `css/css-position/overlay/overlay-transition.html` | 0 / 2 |  |
| `css/css-position/overlay/overlay-user-agent-rules.html` | 0 / 4 |  |
| `css/css-position/parsing/bottom-computed.html` | 3 / 5 |  |
| `css/css-position/parsing/bottom-invalid.html` | 0 / 3 |  |
| `css/css-position/parsing/inset-computed.html` | 0 / 20 |  |
| `css/css-position/parsing/inset-invalid.html` | 0 / 22 |  |
| `css/css-position/parsing/inset-valid.html` | 40 / 50 |  |
| `css/css-position/parsing/left-computed.html` | 3 / 5 |  |
| `css/css-position/parsing/left-invalid.html` | 0 / 3 |  |
| `css/css-position/parsing/position-invalid.html` | 0 / 2 |  |
| `css/css-position/parsing/right-computed.html` | 3 / 5 |  |
| `css/css-position/parsing/right-invalid.html` | 0 / 3 |  |
| `css/css-position/parsing/top-computed.html` | 3 / 5 |  |
| `css/css-position/parsing/top-invalid.html` | 0 / 3 |  |
| `css/css-position/parsing/z-index-invalid.html` | 0 / 4 |  |
| `css/css-position/position-absolute-crash-chrome-005.html` | 0 / 1 | harness: harness timeout exceeded |
| `css/css-position/position-absolute-dynamic-containing-block.html` | 4 / 8 |  |
| `css/css-position/position-absolute-fit-content-auto-margin.html` | 0 / 45 |  |
| `css/css-position/position-absolute-in-inline-002.html` | 0 / 1 |  |
| `css/css-position/position-absolute-in-inline-dynamic.html` | 1 / 9 |  |
| `css/css-position/position-absolute-in-inline-vertical-lr.html` | 1 / 16 |  |
| `css/css-position/position-absolute-in-inline-vertical-writing-modes.html` | 1 / 24 |  |
| `css/css-position/position-absolute-margin-auto-001.html` | 0 / 1 |  |
| `css/css-position/position-absolute-padding-percentage.html` | 1 / 2 |  |
| `css/css-position/position-absolute-percentage-height.html` | 0 / 2 |  |
| `css/css-position/position-absolute-replaced-minmax.html` | 11 / 43 |  |
| `css/css-position/position-absolute-with-negative-sized-imcb.html` | 4 / 30 |  |
| `css/css-position/position-fixed-dynamic-containing-block.html` | 1 / 4 |  |
| `css/css-position/position-relative-015.html` | 19 / 20 |  |
| `css/css-position/position-relative-016.html` | 16 / 18 |  |
| `css/css-position/position-relative-aspect-ratio-002.html` | 2 / 3 |  |
| `css/css-position/position-relative-float-clearance-dynamic.html` | 0 / 1 |  |
| `css/css-position/position-sticky-dynamic-ancestor-001.html` | 0 / 1 |  |
| `css/css-position/static-position/static-position-through-absolute-in-inline-containing-block.html` | 0 / 6 |  |
| `css/css-position/sticky-dialog.html` | 0 / 1 |  |
| `css/css-position/sticky/position-sticky-block-in-sticky-inline.html` | 0 / 1 |  |
| `css/css-position/sticky/position-sticky-bottom.html` | 1 / 3 |  |
| `css/css-position/sticky/position-sticky-float-clearance-dynamic.html` | 0 / 4 |  |
| `css/css-position/sticky/position-sticky-get-bounding-client-rect.html` | 0 / 3 |  |
| `css/css-position/sticky/position-sticky-horizontal-rtl-overconstrained.html` | 0 / 4 |  |
| `css/css-position/sticky/position-sticky-inflow-position.html` | 0 / 1 |  |
| `css/css-position/sticky/position-sticky-inline-block-in-sticky-inline.html` | 0 / 2 |  |
| `css/css-position/sticky/position-sticky-input-box-gets-focused-after-scroll.html` | 0 / 1 |  |
| `css/css-position/sticky/position-sticky-left-and-right-overconstrained.html` | 0 / 4 |  |
| `css/css-position/sticky/position-sticky-left.html` | 1 / 3 |  |
| `css/css-position/sticky/position-sticky-margins.html` | 1 / 3 |  |
| `css/css-position/sticky/position-sticky-nested-bottom.html` | 2 / 5 |  |
| `css/css-position/sticky/position-sticky-nested-left.html` | 1 / 5 |  |
| `css/css-position/sticky/position-sticky-nested-right.html` | 2 / 5 |  |
| `css/css-position/sticky/position-sticky-nested-top.html` | 1 / 5 |  |
| `css/css-position/sticky/position-sticky-offset-overflow.html` | 0 / 1 |  |
| `css/css-position/sticky/position-sticky-offset-top-left.html` | 0 / 2 |  |
| `css/css-position/sticky/position-sticky-overflow-padding.html` | 2 / 3 |  |
| `css/css-position/sticky/position-sticky-right.html` | 1 / 3 |  |
| `css/css-position/sticky/position-sticky-root-scroller.html` | 0 / 1 |  |
| `css/css-position/sticky/position-sticky-single-axis-basic.html` | 0 / 2 |  |
| `css/css-position/sticky/position-sticky-single-axis-dynamic.html` | 0 / 1 |  |
| `css/css-position/sticky/position-sticky-single-axis-nested.html` | 0 / 1 |  |
| `css/css-position/sticky/position-sticky-single-axis-used-values.html` | 0 / 1 |  |
| `css/css-position/sticky/position-sticky-top-and-bottom-overconstrained.html` | 0 / 4 |  |
| `css/css-position/sticky/position-sticky-top-and-bottom.html` | 0 / 2 |  |
| `css/css-position/sticky/position-sticky-top.html` | 1 / 3 |  |
| `css/css-position/sticky/position-sticky-transforms-translate.html` | 1 / 3 |  |
| `css/css-position/sticky/position-sticky-transforms.html` | 0 / 3 |  |
| `css/css-sizing/abspos-intrinsic-height-inset-percentage-child.html` | 3 / 6 |  |
| `css/css-sizing/animation/aspect-ratio-interpolation-degenerate.html` | 2 / 12 |  |
| `css/css-sizing/animation/aspect-ratio-interpolation-sideways-lr.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/aspect-ratio-interpolation-sideways-rl.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/aspect-ratio-interpolation-vertical-lr.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/aspect-ratio-interpolation-vertical-rl.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/aspect-ratio-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/box-sizing-no-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/height-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/height-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/height-no-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/max-height-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/max-height-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/max-width-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/max-width-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/min-height-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/min-height-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/min-width-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/min-width-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/stretch-function-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/width-composition.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/animation/width-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/aspect-ratio-affects-container-width-when-height-changes.html` | 1 / 2 |  |
| `css/css-sizing/aspect-ratio/abspos-intrinsic-block-size.html` | 24 / 32 |  |
| `css/css-sizing/aspect-ratio/aspect-ratio-automatic-minimum.html` | 1 / 2 |  |
| `css/css-sizing/aspect-ratio/aspect-ratio-minimum-size-overflow-clip.html` | 2 / 4 |  |
| `css/css-sizing/aspect-ratio/aspect-ratio-minimum-size-single-axis-scroll-container.html` | 2 / 4 |  |
| `css/css-sizing/aspect-ratio/box-sizing-dimensions.html` | 5 / 8 |  |
| `css/css-sizing/aspect-ratio/box-sizing-squashed.html` | 5 / 16 |  |
| `css/css-sizing/aspect-ratio/flex-aspect-ratio-orthogonal-percentage-child.html` | 0 / 4 |  |
| `css/css-sizing/aspect-ratio/intrinsic-contribution-transferred-min-width-001.html` | 1 / 3 |  |
| `css/css-sizing/aspect-ratio/parsing/aspect-ratio-computed.html` | 4 / 13 |  |
| `css/css-sizing/aspect-ratio/parsing/aspect-ratio-invalid.html` | 0 / 11 |  |
| `css/css-sizing/aspect-ratio/parsing/aspect-ratio-valid.html` | 7 / 14 |  |
| `css/css-sizing/aspect-ratio/parsing/aspect-ratio.html` | 5 / 11 |  |
| `css/css-sizing/aspect-ratio/quirks-mode-003.html` | 0 / 1 |  |
| `css/css-sizing/aspect-ratio/quirks-mode-stretch-block-size.html` | 1 / 3 |  |
| `css/css-sizing/aspect-ratio/replaced-element-028.html` | 0 / 1 |  |
| `css/css-sizing/aspect-ratio/replaced-element-042.html` | 0 / 4 |  |
| `css/css-sizing/aspect-ratio/replaced-element-043.html` | 38 / 180 |  |
| `css/css-sizing/aspect-ratio/replaced-element-044.html` | 0 / 4 |  |
| `css/css-sizing/aspect-ratio/replaced-element-intrinsic-contribution-transferred-min-width-001.html` | 1 / 3 |  |
| `css/css-sizing/aspect-ratio/sign-function-aspect-ratio.html` | 0 / 1 |  |
| `css/css-sizing/aspect-ratio/table-element-002.html` | 4 / 5 |  |
| `css/css-sizing/aspect-ratio/table-element-intrinsic-contribution-001.html` | 0 / 1 |  |
| `css/css-sizing/available-height-for-replaced-content-001.html` | 0 / 1 |  |
| `css/css-sizing/button-min-width.html` | 0 / 1 |  |
| `css/css-sizing/contain-intrinsic-size/animation/contain-intrinsic-size-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/contain-intrinsic-size/auto-003.html` | 0 / 1 |  |
| `css/css-sizing/contain-intrinsic-size/auto-004.html` | 0 / 1 |  |
| `css/css-sizing/contain-intrinsic-size/auto-006.html` | 1 / 19 |  |
| `css/css-sizing/contain-intrinsic-size/auto-008.html` | 2 / 3 |  |
| `css/css-sizing/contain-intrinsic-size/auto-009.html` | 0 / 2 |  |
| `css/css-sizing/contain-intrinsic-size/auto-010.html` | 0 / 2 |  |
| `css/css-sizing/contain-intrinsic-size/auto-011.html` | 0 / 2 |  |
| `css/css-sizing/contain-intrinsic-size/auto-012.html` | 1 / 7 |  |
| `css/css-sizing/contain-intrinsic-size/auto-013.html` | 0 / 1 |  |
| `css/css-sizing/contain-intrinsic-size/auto-014.html` | 0 / 2 |  |
| `css/css-sizing/contain-intrinsic-size/auto-015.html` | 0 / 1 |  |
| `css/css-sizing/contain-intrinsic-size/auto-016.html` | 0 / 1 |  |
| `css/css-sizing/contain-intrinsic-size/auto-017.html` | 0 / 1 |  |
| `css/css-sizing/contain-intrinsic-size/auto-018.html` | 0 / 1 |  |
| `css/css-sizing/contain-intrinsic-size/contain-intrinsic-size-009.html` | 0 / 7 |  |
| `css/css-sizing/contain-intrinsic-size/contain-intrinsic-size-028.html` | 0 / 48 |  |
| `css/css-sizing/contain-intrinsic-size/contain-intrinsic-size-029.html` | 0 / 8 |  |
| `css/css-sizing/contain-intrinsic-size/contain-intrinsic-size-030.html` | 0 / 24 |  |
| `css/css-sizing/contain-intrinsic-size/contain-intrinsic-size-031.html` | 0 / 12 |  |
| `css/css-sizing/contain-intrinsic-size/contain-intrinsic-size-032.html` | 1 / 9 |  |
| `css/css-sizing/contain-intrinsic-size/contain-intrinsic-size-logical-003.html` | 0 / 48 |  |
| `css/css-sizing/contain-intrinsic-size/forget-on-disconnect-in-iframe.html` | 0 / 1 |  |
| `css/css-sizing/contain-intrinsic-size/parsing/contain-intrinsic-size-computed.html` | 0 / 21 |  |
| `css/css-sizing/contain-intrinsic-size/parsing/contain-intrinsic-size-invalid.html` | 0 / 40 |  |
| `css/css-sizing/contain-intrinsic-size/parsing/contain-intrinsic-size-valid.html` | 24 / 27 |  |
| `css/css-sizing/fieldset-intrinsic-size-percent.html` | 0 / 12 |  |
| `css/css-sizing/fit-content-length-percentage-table-cell-min-width.html` | 1 / 5 |  |
| `css/css-sizing/form-control-in-inline-content-intrinsic-size-001.html` | 8 / 9 |  |
| `css/css-sizing/image-min-max-content-intrinsic-size-change-009.html` | 0 / 8 | harness: harness timeout exceeded |
| `css/css-sizing/intrinsic-percent-replaced-033.html` | 0 / 9 |  |
| `css/css-sizing/intrinsic-size-fallback-replaced.html` | 6 / 8 |  |
| `css/css-sizing/keyword-min-max-width-with-fixed-width-contribution.html` | 0 / 3 |  |
| `css/css-sizing/keyword-sizes-for-intrinsic-contributions-002.html` | 0 / 8 |  |
| `css/css-sizing/keyword-sizes-for-intrinsic-contributions.html` | 9 / 36 |  |
| `css/css-sizing/keyword-sizes-on-abspos.html` | 9 / 60 |  |
| `css/css-sizing/keyword-sizes-on-flex-item-001.html` | 10 / 74 |  |
| `css/css-sizing/keyword-sizes-on-flex-item-002.html` | 19 / 74 |  |
| `css/css-sizing/keyword-sizes-on-floated-element.html` | 25 / 74 |  |
| `css/css-sizing/keyword-sizes-on-inline-block.html` | 25 / 74 |  |
| `css/css-sizing/keyword-sizes-on-replaced-element.html` | 39 / 84 |  |
| `css/css-sizing/min-width-min-content-contribution.html` | 2 / 6 |  |
| `css/css-sizing/parsing/box-sizing-invalid.html` | 0 / 7 |  |
| `css/css-sizing/parsing/height-invalid.html` | 0 / 4 |  |
| `css/css-sizing/parsing/height-valid.html` | 9 / 10 |  |
| `css/css-sizing/parsing/max-height-computed.html` | 3 / 12 |  |
| `css/css-sizing/parsing/max-height-invalid.html` | 0 / 4 |  |
| `css/css-sizing/parsing/max-height-valid.html` | 9 / 10 |  |
| `css/css-sizing/parsing/max-size-invalid.html` | 0 / 10 |  |
| `css/css-sizing/parsing/max-size-shorthand.html` | 0 / 15 |  |
| `css/css-sizing/parsing/max-size-valid.html` | 12 / 14 |  |
| `css/css-sizing/parsing/max-width-computed.html` | 3 / 12 |  |
| `css/css-sizing/parsing/max-width-invalid.html` | 0 / 4 |  |
| `css/css-sizing/parsing/max-width-valid.html` | 9 / 10 |  |
| `css/css-sizing/parsing/min-height-computed.html` | 2 / 11 |  |
| `css/css-sizing/parsing/min-height-invalid.html` | 0 / 11 |  |
| `css/css-sizing/parsing/min-height-valid.html` | 9 / 10 |  |
| `css/css-sizing/parsing/min-size-invalid.html` | 0 / 10 |  |
| `css/css-sizing/parsing/min-size-shorthand.html` | 0 / 15 |  |
| `css/css-sizing/parsing/min-size-valid.html` | 12 / 14 |  |
| `css/css-sizing/parsing/min-width-computed.html` | 2 / 11 |  |
| `css/css-sizing/parsing/min-width-invalid.html` | 0 / 11 |  |
| `css/css-sizing/parsing/min-width-valid.html` | 9 / 10 |  |
| `css/css-sizing/parsing/size-invalid.html` | 0 / 6 |  |
| `css/css-sizing/parsing/size-shorthand.html` | 0 / 12 |  |
| `css/css-sizing/parsing/size-valid.html` | 9 / 10 |  |
| `css/css-sizing/parsing/stretch-function.html` | 36 / 100 |  |
| `css/css-sizing/parsing/width-invalid.html` | 0 / 4 |  |
| `css/css-sizing/parsing/width-valid.html` | 9 / 10 |  |
| `css/css-sizing/percentage-height-in-flexbox.html` | 0 / 2 |  |
| `css/css-sizing/percentage-height-inside-grid-item.html` | 8 / 11 |  |
| `css/css-sizing/percentage-height-replaced-content-in-auto-cb.html` | 0 / 1 |  |
| `css/css-sizing/replaced-element-max-content-contribution-transferred-size.html` | 0 / 5 |  |
| `css/css-sizing/replaced-element-transferred-size-flex.html` | 0 / 3 |  |
| `css/css-sizing/replaced-fractional-height-from-aspect-ratio-2.html` | 0 / 1 |  |
| `css/css-sizing/replaced-keyword-max-width-contribution.html` | 0 / 3 |  |
| `css/css-sizing/responsive-iframe/parsing/frame-sizing-computed.html` | 0 / 5 |  |
| `css/css-sizing/responsive-iframe/responsive-iframe-dom-content-loaded.html` | 0 / 1 | harness: harness timeout exceeded |
| `css/css-sizing/responsive-iframe/responsive-iframe-icb.html` | 0 / 1 |  |
| `css/css-sizing/responsive-iframe/responsive-iframe-navigation-unsized.html` | 0 / 1 | harness: harness timeout exceeded |
| `css/css-sizing/responsive-iframe/responsive-iframe-navigation.html` | 0 / 1 | harness: harness timeout exceeded |
| `css/css-sizing/responsive-iframe/responsive-iframe-request-resize-error.html` | 0 / 2 |  |
| `css/css-sizing/responsive-iframe/responsive-iframe-value.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/responsive-iframe/responsive-iframe-zoom.html` | 0 / 1 |  |
| `css/css-sizing/size-shorthand-serialization.tentative.html` | 3 / 15 |  |
| `css/css-sizing/stretch/aspect-ratio-1.html` | 3 / 4 |  |
| `css/css-sizing/stretch/aspect-ratio-2.html` | 1 / 18 |  |
| `css/css-sizing/stretch/auto-margins-1.html` | 1 / 2 |  |
| `css/css-sizing/stretch/block-height-001.html` | 9 / 18 |  |
| `css/css-sizing/stretch/block-height-002.html` | 2 / 4 |  |
| `css/css-sizing/stretch/block-height-004.html` | 0 / 8 |  |
| `css/css-sizing/stretch/block-height-005.html` | 0 / 4 |  |
| `css/css-sizing/stretch/block-height-007.html` | 5 / 20 |  |
| `css/css-sizing/stretch/block-height-008.html` | 0 / 160 |  |
| `css/css-sizing/stretch/block-height-011.html` | 0 / 8 |  |
| `css/css-sizing/stretch/flex-basis-1.html` | 1 / 5 |  |
| `css/css-sizing/stretch/flex-item-height-001.html` | 0 / 2 |  |
| `css/css-sizing/stretch/flex-item-height-002.html` | 0 / 1 |  |
| `css/css-sizing/stretch/flex-item-height-003.html` | 0 / 1 |  |
| `css/css-sizing/stretch/flex-line-003.html` | 1 / 4 |  |
| `css/css-sizing/stretch/flex-line-004.html` | 3 / 4 |  |
| `css/css-sizing/stretch/flex-stretch-min-max-cross-001.html` | 0 / 1 |  |
| `css/css-sizing/stretch/indefinite-4.html` | 0 / 1 |  |
| `css/css-sizing/stretch/parsing.html` | 13 / 17 |  |
| `css/css-sizing/stretch/replaced-stretch-height-001.html` | 0 / 1 |  |
| `css/css-sizing/stretch/stretch-alias-block-size-001.tentative.html` | 10 / 46 |  |
| `css/css-sizing/stretch/stretch-alias-inline-size-001.tentative.html` | 10 / 46 |  |
| `css/css-sizing/stretch/stretch-alias-max-block-size-001.tentative.html` | 10 / 45 |  |
| `css/css-sizing/stretch/stretch-alias-max-inline-size-001.tentative.html` | 10 / 45 |  |
| `css/css-sizing/stretch/stretch-alias-min-block-size-001.tentative.html` | 10 / 46 |  |
| `css/css-sizing/stretch/stretch-alias-min-inline-size-001.tentative.html` | 10 / 46 |  |
| `css/css-sizing/stretch/stretch-block-size-001.html` | 10 / 46 |  |
| `css/css-sizing/stretch/stretch-block-size-002.html` | 0 / 36 |  |
| `css/css-sizing/stretch/stretch-block-size-003.html` | 0 / 36 |  |
| `css/css-sizing/stretch/stretch-inline-size-001.html` | 10 / 46 |  |
| `css/css-sizing/stretch/stretch-inline-size-002.html` | 0 / 36 |  |
| `css/css-sizing/stretch/stretch-inline-size-003.html` | 0 / 36 |  |
| `css/css-sizing/stretch/stretch-max-block-size-001.html` | 10 / 45 |  |
| `css/css-sizing/stretch/stretch-max-inline-size-001.html` | 10 / 45 |  |
| `css/css-sizing/stretch/stretch-min-block-size-001.html` | 10 / 46 |  |
| `css/css-sizing/stretch/stretch-min-inline-size-001.html` | 10 / 46 |  |
| `css/css-sizing/stretch/stretch-table-001.html` | 6 / 7 |  |
| `css/css-sizing/svg-intrinsic-size-001.html` | 4 / 5 |  |
| `css/css-sizing/svg-intrinsic-size-002.html` | 4 / 5 |  |
| `css/css-sizing/svg-intrinsic-size-003.html` | 4 / 5 |  |
| `css/css-sizing/svg-intrinsic-size-008.html` | 4 / 5 |  |
| `css/css-sizing/svg-intrinsic-size-011.html` | 1 / 4 |  |
| `css/css-sizing/svg-intrinsic-size-012.html` | 115 / 120 |  |
| `css/css-sizing/svg-intrinsic-size-zero-img-and-object.html` | 0 / 14 | harness: harness timeout exceeded |
| `css/css-sizing/table-cell-definite-height-transferred-size.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-sizing/table-percentage-max-width-beside-float.html` | 0 / 1 |  |
| `css/css-sizing/table-percentage-min-width-below-float.html` | 0 / 1 |  |
| `css/css-sizing/table-percentage-min-width-beside-float.html` | 0 / 1 |  |
| `css/css-tables/absolute-tables-003.html` | 2 / 4 |  |
| `css/css-tables/absolute-tables-005.html` | 2 / 4 |  |
| `css/css-tables/absolute-tables-height-001.html` | 10 / 11 |  |
| `css/css-tables/animations/border-spacing-interpolation.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/css-tables/border-writing-mode-dynamic-001.html` | 0 / 1 |  |
| `css/css-tables/bounding-box-computation-1.html` | 8 / 12 |  |
| `css/css-tables/bounding-box-computation-2.html` | 8 / 12 |  |
| `css/css-tables/bounding-box-computation-3.html` | 8 / 10 |  |
| `css/css-tables/caption-orthogonal-margin-in-table-block-axis.html` | 0 / 2 |  |
| `css/css-tables/caption-writing-mode-001.html` | 0 / 2 |  |
| `css/css-tables/col-offsetwidth-span-starting-inside-spanning-cell.html` | 4 / 22 |  |
| `css/css-tables/col-offsetwidth-spanning-cell.html` | 4 / 6 |  |
| `css/css-tables/col-width-zoomed-cell-001.html` | 7 / 10 |  |
| `css/css-tables/col_removal.html` | 0 / 1 |  |
| `css/css-tables/colspan-fixed-col-zoom-001.html` | 2 / 6 |  |
| `css/css-tables/column-track-merging.html` | 11 / 13 |  |
| `css/css-tables/fixed-col-cell-width-zoom-001.html` | 1 / 4 |  |
| `css/css-tables/fixed-layout-1.html` | 4 / 5 |  |
| `css/css-tables/fixed-layout-2.html` | 0 / 7 |  |
| `css/css-tables/fixed-layout-excess-width-distribution-001.html` | 0 / 1 |  |
| `css/css-tables/height-distribution/computing-row-measure-0.html` | 2 / 4 |  |
| `css/css-tables/height-distribution/computing-row-measure-1.html` | 3 / 4 |  |
| `css/css-tables/height-distribution/percentage-sizing-of-table-cell-children.html` | 7 / 10 | harness: 1 duplicate test name: "Unresolvable percentage heights are resolved as 0px in first pass (scrollable overflow)" |
| `css/css-tables/html-to-css-mapping-1.html` | 3 / 4 |  |
| `css/css-tables/html-to-css-mapping-2.html` | 16 / 25 |  |
| `css/css-tables/html5-table-formatting-1.html` | 2 / 6 |  |
| `css/css-tables/html5-table-formatting-2.html` | 6 / 12 |  |
| `css/css-tables/html5-table-formatting-3.html` | 7 / 8 |  |
| `css/css-tables/inheritance.html` | 0 / 10 |  |
| `css/css-tables/parsing/border-collapse-computed.html` | 0 / 2 |  |
| `css/css-tables/parsing/border-collapse-invalid.html` | 0 / 2 |  |
| `css/css-tables/parsing/border-spacing-computed.html` | 0 / 6 |  |
| `css/css-tables/parsing/border-spacing-invalid.html` | 0 / 4 |  |
| `css/css-tables/parsing/border-spacing-valid.html` | 3 / 4 |  |
| `css/css-tables/parsing/caption-side-computed.html` | 0 / 2 |  |
| `css/css-tables/parsing/caption-side-invalid.html` | 0 / 4 |  |
| `css/css-tables/parsing/empty-cells-computed.html` | 0 / 2 |  |
| `css/css-tables/parsing/empty-cells-invalid.html` | 0 / 2 |  |
| `css/css-tables/parsing/table-layout-computed.html` | 0 / 2 |  |
| `css/css-tables/parsing/table-layout-invalid.html` | 0 / 2 |  |
| `css/css-tables/percent-height-child-in-fractional-height-row.html` | 0 / 3 |  |
| `css/css-tables/percent-height-overflow-auto-in-restricted-block-size-cell.html` | 0 / 1 |  |
| `css/css-tables/percent-width-ignored-002.tentative.html` | 0 / 1 |  |
| `css/css-tables/row-fixed-height-percent-cell-002.html` | 0 / 7 |  |
| `css/css-tables/table-cell-writing-mode-computed.html` | 0 / 1 |  |
| `css/css-tables/table-min-max-width-intrinsic-contribution.html` | 2 / 4 |  |
| `css/css-tables/table-model-fixup-2.html` | 17 / 40 |  |
| `css/css-tables/table-model-fixup.html` | 6 / 11 |  |
| `css/css-tables/table-stretch-in-flex-and-grid.html` | 5 / 6 |  |
| `css/css-tables/tentative/baseline-table.html` | 3 / 15 |  |
| `css/css-tables/tentative/baseline-td.html` | 2 / 5 |  |
| `css/css-tables/tentative/caption.html` | 11 / 13 |  |
| `css/css-tables/tentative/colspan-redistribution.html` | 18 / 32 |  |
| `css/css-tables/tentative/column-widths.html` | 32 / 33 |  |
| `css/css-tables/tentative/position-sticky-container.html` | 0 / 3 |  |
| `css/css-tables/tentative/rowspan-height-redistribution.html` | 4 / 24 |  |
| `css/css-tables/tentative/table-fixed-minmax.html` | 4 / 8 |  |
| `css/css-tables/tentative/table-height-redistribution.html` | 16 / 31 |  |
| `css/css-tables/tentative/table-minmax.html` | 12 / 16 |  |
| `css/css-tables/tentative/table-quirks.html` | 4 / 7 |  |
| `css/css-tables/tentative/table-rows-with-zero-columns.html` | 0 / 12 |  |
| `css/css-tables/tentative/table-width-redistribution-fixed-padding.html` | 7 / 15 |  |
| `css/css-tables/tentative/table-width-redistribution-fixed.html` | 21 / 26 |  |
| `css/css-tables/tentative/table-width-redistribution.html` | 19 / 22 |  |
| `css/css-tables/tentative/tbody-height-redistribution.html` | 1 / 12 |  |
| `css/css-tables/tentative/td-box-sizing-001.html` | 13 / 14 |  |
| `css/css-tables/tentative/td-box-sizing-002.html` | 13 / 15 |  |
| `css/css-tables/tentative/td-box-sizing-003.html` | 8 / 11 |  |
| `css/css-tables/visibility-collapse-col-001.html` | 1 / 2 |  |
| `css/css-tables/visibility-collapse-col-002.html` | 1 / 2 |  |
| `css/css-tables/visibility-collapse-col-003.html` | 1 / 2 |  |
| `css/css-tables/visibility-collapse-col-004-dynamic.html` | 0 / 2 |  |
| `css/css-tables/visibility-collapse-col-005.html` | 1 / 2 |  |
| `css/css-tables/visibility-collapse-colspan-001.html` | 1 / 2 |  |
| `css/css-tables/visibility-collapse-colspan-002.html` | 1 / 2 |  |
| `css/css-tables/visibility-collapse-colspan-004.html` | 0 / 2 |  |
| `css/css-tables/visibility-collapse-row-001.html` | 1 / 2 |  |
| `css/css-tables/visibility-collapse-row-002-dynamic.html` | 1 / 2 |  |
| `css/css-tables/visibility-collapse-row-003-dynamic.html` | 1 / 2 |  |
| `css/css-tables/visibility-collapse-row-004.html` | 0 / 1 |  |
| `css/css-tables/visibility-collapse-row-005.html` | 0 / 2 |  |
| `css/css-tables/visibility-collapse-row-group-001.html` | 2 / 5 |  |
| `css/css-tables/visibility-collapse-row-group-002.html` | 1 / 2 |  |
| `css/css-tables/visibility-collapse-rowcol-001.html` | 0 / 2 |  |
| `css/css-tables/visibility-collapse-rowcol-002.html` | 0 / 2 |  |
| `css/css-tables/visibility-collapse-rowspan-002-border-separate.html` | 4 / 6 |  |
| `css/css-tables/visibility-collapse-rowspan-002.html` | 4 / 6 |  |
| `css/css-tables/visibility-collapse-rowspan-003-border-separate.html` | 5 / 6 |  |
| `css/css-tables/visibility-collapse-rowspan-003.html` | 5 / 6 |  |
| `css/css-tables/visibility-collapse-rowspan-004-dynamic.html` | 14 / 18 |  |
| `css/css-tables/visibility-hidden-row-001.html` | 2 / 3 |  |
| `css/css-tables/visibility-hidden-row-002.html` | 2 / 3 |  |
| `css/css-tables/width-distribution/colspan-fixed-column-min-content.html` | 0 / 11 |  |
| `css/css-tables/width-distribution/computing-column-measure-1.html` | 0 / 4 |  |
| `css/css-tables/width-distribution/computing-column-measure-2.html` | 0 / 1 |  |
| `css/css-tables/width-distribution/computing-table-width-0.html` | 0 / 1 |  |
| `css/css-tables/width-distribution/distribution-algo-min-content-percent-guess.html` | 0 / 3 |  |
| `css/css-tables/width-distribution/td-max-width-auto-layout.html` | 3 / 4 |  |
| `css/css-tables/width-distribution/td-min-width-auto-layout.html` | 3 / 4 |  |
| `css/css-tables/width-distribution/td-with-subpixel-padding-vertical-rl.html` | 0 / 1 |  |
| `css/cssom-view/DOMRectList.html` | 0 / 2 |  |
| `css/cssom-view/Element-currentCSSZoom.html` | 0 / 2 |  |
| `css/cssom-view/HTMLBody-ScrollArea_quirksmode.html` | 3 / 10 |  |
| `css/cssom-view/MediaQueryList-addListener-handleEvent.html` | 0 / 6 |  |
| `css/cssom-view/MediaQueryList-addListener-removeListener.html` | 1 / 8 |  |
| `css/cssom-view/MediaQueryList-change-event-after-matches-read.html` | 0 / 2 |  |
| `css/cssom-view/MediaQueryList-change-event-matches-value.html` | 0 / 1 |  |
| `css/cssom-view/MediaQueryList-extends-EventTarget-interop.html` | 1 / 8 |  |
| `css/cssom-view/MediaQueryList-extends-EventTarget.html` | 1 / 7 |  |
| `css/cssom-view/MediaQueryListEvent.html` | 0 / 6 |  |
| `css/cssom-view/checkVisibility.html` | 0 / 21 |  |
| `css/cssom-view/client-props-input.html` | 0 / 1 |  |
| `css/cssom-view/client-scroll-props-input.html` | 0 / 2 |  |
| `css/cssom-view/cssom-geometryutils-connected-callback.html` | 0 / 2 |  |
| `css/cssom-view/cssom-geometryutils-convertPointFromNode.html` | 0 / 20 |  |
| `css/cssom-view/cssom-geometryutils-convertQuadFromNode.html` | 0 / 18 |  |
| `css/cssom-view/cssom-geometryutils-convertRectFromNode.html` | 0 / 18 |  |
| `css/cssom-view/cssom-geometryutils-cross-origin-path.https.html` | 0 / 2 | harness: harness timeout exceeded |
| `css/cssom-view/cssom-geometryutils-document-domain.html` | 0 / 1 |  |
| `css/cssom-view/cssom-geometryutils-element-types.html` | 1 / 41 |  |
| `css/cssom-view/cssom-geometryutils-fragmentation.html` | 0 / 4 |  |
| `css/cssom-view/cssom-geometryutils-getBoxQuads-options.html` | 0 / 17 |  |
| `css/cssom-view/cssom-geometryutils-lifecycle.html` | 0 / 4 |  |
| `css/cssom-view/cssom-geometryutils-same-origin-iframe.html` | 0 / 2 |  |
| `css/cssom-view/cssom-geometryutils-shadow-dom.html` | 0 / 2 |  |
| `css/cssom-view/cssom-geometryutils-text.html` | 0 / 2 |  |
| `css/cssom-view/cssom-geometryutils-transforms.html` | 0 / 10 |  |
| `css/cssom-view/cssom-getBoundingClientRect-003.html` | 0 / 2 |  |
| `css/cssom-view/cssom-getBoxQuads-001.html` | 0 / 6 |  |
| `css/cssom-view/cssom-getBoxQuads-002.html` | 0 / 1 |  |
| `css/cssom-view/cssom-view-img-attributes-001.html` | 0 / 4 |  |
| `css/cssom-view/element-scroll-promise-after-removal.html` | 0 / 5 |  |
| `css/cssom-view/element-scroll-promise-interruption.html` | 0 / 14 |  |
| `css/cssom-view/element-scroll-promises.html` | 0 / 24 |  |
| `css/cssom-view/elementFromPoint-002.html` | 0 / 1 |  |
| `css/cssom-view/elementFromPoint-003.html` | 0 / 1 |  |
| `css/cssom-view/elementFromPoint-dynamic-anon-box.html` | 0 / 1 |  |
| `css/cssom-view/elementFromPoint-list-001.html` | 0 / 10 |  |
| `css/cssom-view/elementFromPoint-mixed-font-sizes.html` | 0 / 1 |  |
| `css/cssom-view/elementFromPoint-negative-z-index-inline-overflow-clip.html` | 0 / 1 |  |
| `css/cssom-view/elementFromPoint-negative-z-index-inline.html` | 3 / 8 |  |
| `css/cssom-view/elementFromPoint-visibility-hidden-resizer.html` | 0 / 1 |  |
| `css/cssom-view/elementFromPoint.html` | 6 / 11 |  |
| `css/cssom-view/elementFromPosition.html` | 11 / 16 |  |
| `css/cssom-view/elementsFromPoint-iframes.html` | 1 / 2 |  |
| `css/cssom-view/elementsFromPoint-inline-htb-rtl.html` | 0 / 1 |  |
| `css/cssom-view/elementsFromPoint-inline-self-painting.html` | 3 / 4 |  |
| `css/cssom-view/elementsFromPoint-inline-vlr-rtl.html` | 0 / 1 |  |
| `css/cssom-view/elementsFromPoint-inline-vrl-ltr.html` | 0 / 1 |  |
| `css/cssom-view/elementsFromPoint-inline-vrl-rtl.html` | 0 / 1 |  |
| `css/cssom-view/elementsFromPoint-invalid-cases.html` | 2 / 3 |  |
| `css/cssom-view/elementsFromPoint-shadowroot.html` | 2 / 3 |  |
| `css/cssom-view/elementsFromPoint-simple.html` | 1 / 6 |  |
| `css/cssom-view/elementsFromPoint-svg-text.html` | 0 / 4 |  |
| `css/cssom-view/elementsFromPoint-svg.html` | 0 / 6 |  |
| `css/cssom-view/elementsFromPoint-table.html` | 0 / 4 |  |
| `css/cssom-view/elementsFromPoint.html` | 6 / 9 |  |
| `css/cssom-view/focused-text-field-resize-does-not-scroll-viewport.html` | 0 / 2 |  |
| `css/cssom-view/getBoundingClientRect-content-visibility-hidden.html` | 0 / 0 | harness: harness timeout exceeded |
| `css/cssom-view/getBoundingClientRect-empty-inline-002.html` | 2 / 4 |  |
| `css/cssom-view/getBoundingClientRect-empty-inline.html` | 0 / 1 |  |
| `css/cssom-view/getBoundingClientRect-newline.html` | 0 / 1 |  |
| `css/cssom-view/getBoundingClientRect-scroll.html` | 5 / 6 |  |
| `css/cssom-view/getBoundingClientRect-shy.html` | 0 / 12 |  |
| `css/cssom-view/getBoundingClientRect-svg.html` | 0 / 3 |  |
| `css/cssom-view/getBoundingClientRect-zoom.html` | 2 / 5 |  |
| `css/cssom-view/getClientRects-br-htb-ltr.html` | 0 / 1 |  |
| `css/cssom-view/getClientRects-br-htb-rtl.html` | 0 / 1 |  |
| `css/cssom-view/getClientRects-br-vlr-ltr.html` | 0 / 1 |  |
| `css/cssom-view/getClientRects-br-vlr-rtl.html` | 0 / 1 |  |
| `css/cssom-view/getClientRects-br-vrl-ltr.html` | 0 / 1 |  |
| `css/cssom-view/getClientRects-br-vrl-rtl.html` | 0 / 1 |  |
| `css/cssom-view/getClientRects-inline-atomic-child.html` | 0 / 3 |  |
| `css/cssom-view/getClientRects-inline-with-block-child.html` | 0 / 1 |  |
| `css/cssom-view/getClientRects-zoom.html` | 2 / 5 |  |
| `css/cssom-view/idlharness.html` | 0 / 1 |  |
| `css/cssom-view/image-x-y-zoom.html` | 0 / 2 |  |
| `css/cssom-view/inheritance.html` | 0 / 2 |  |
| `css/cssom-view/matchMedia-display-none-iframe.html` | 0 / 0 | the harness did not finish |
| `css/cssom-view/matchMedia.html` | 6 / 10 |  |
| `css/cssom-view/mouseEvent-offsetXY-svg.html` | 0 / 4 | harness: Unhandled rejection: element click intercepted error |
| `css/cssom-view/negativeMargins.html` | 1 / 2 |  |
| `css/cssom-view/offsetParent-body-and-html.html` | 5 / 6 |  |
| `css/cssom-view/offsetParent-fixed.html` | 0 / 2 |  |
| `css/cssom-view/offsetParent_element_test.html` | 0 / 2 |  |
| `css/cssom-view/offsetTop-offsetLeft-nested-offsetParents.html` | 0 / 1 |  |
| `css/cssom-view/offsetTop-offsetLeft-with-zoom.html` | 1 / 2 |  |
| `css/cssom-view/offsetTopLeft-empty-inline-offset.html` | 0 / 6 |  |
| `css/cssom-view/offsetTopLeft-empty-inline.html` | 0 / 3 |  |
| `css/cssom-view/offsetTopLeft-inline-offsetParent.html` | 13 / 37 |  |
| `css/cssom-view/offsetTopLeft-leading-space-inline.html` | 0 / 3 |  |
| `css/cssom-view/offsetTopLeft-trailing-space-inline.html` | 0 / 3 |  |
| `css/cssom-view/parsing/scroll-behavior-computed.html` | 0 / 2 |  |
| `css/cssom-view/parsing/scroll-behavior-invalid.html` | 0 / 3 |  |
| `css/cssom-view/position-sticky-root-scroller-with-scroll-behavior.html` | 0 / 1 |  |
| `css/cssom-view/range-bounding-client-rect-rtl-ligature-split.html` | 0 / 1 |  |
| `css/cssom-view/range-bounding-client-rect-with-display-contents.html` | 0 / 1 |  |
| `css/cssom-view/range-bounding-client-rect-with-nested-text.html` | 0 / 1 |  |
| `css/cssom-view/range-bounding-client-rect-with-shadow-dom.html` | 0 / 4 |  |
| `css/cssom-view/range-client-rects-surrogate-indexing.html` | 0 / 1 |  |
| `css/cssom-view/resizeTo-negative.html` | 0 / 1 |  |
| `css/cssom-view/screen-detached-frame.html` | 0 / 1 |  |
| `css/cssom-view/scroll-behavior-default-css.html` | 2 / 3 |  |
| `css/cssom-view/scroll-behavior-element.html` | 17 / 39 |  |
| `css/cssom-view/scroll-behavior-main-frame-root.html` | 3 / 40 |  |
| `css/cssom-view/scroll-behavior-main-frame-window.html` | 3 / 28 |  |
| `css/cssom-view/scroll-behavior-scrollintoview-nested.html` | 1 / 2 |  |
| `css/cssom-view/scroll-behavior-smooth-navigation.html` | 1 / 3 | harness: harness timeout exceeded |
| `css/cssom-view/scroll-behavior-smooth-positions.html` | 19 / 23 |  |
| `css/cssom-view/scroll-behavior-smooth.html` | 1 / 3 |  |
| `css/cssom-view/scroll-behavior-subframe-root.html` | 3 / 40 |  |
| `css/cssom-view/scroll-behavior-subframe-window.html` | 3 / 28 |  |
| `css/cssom-view/scroll-clamp-after-transform-shrinks-overflow.html` | 0 / 1 |  |
| `css/cssom-view/scroll-overflow-clip-quirks-001.html` | 0 / 1 |  |
| `css/cssom-view/scroll-overflow-clip-quirks-002.html` | 0 / 1 |  |
| `css/cssom-view/scroll-target-into-view-fragment-in-same-origin-subframe.html` | 0 / 3 | harness: harness timeout exceeded |
| `css/cssom-view/scroll-width-with-over-constrained-block-in-inline.html` | 1 / 2 |  |
| `css/cssom-view/scroll-zoom.html` | 2 / 3 |  |
| `css/cssom-view/scrollIntoView-align-scrollport-covering-child.html` | 0 / 1 |  |
| `css/cssom-view/scrollIntoView-container.html` | 3 / 5 |  |
| `css/cssom-view/scrollIntoView-fixed-outside-of-viewport.html` | 0 / 1 | harness: Uncaught { message: 'assert_unreached: Any scroll event should not be observed Reached unreachable code', stack: 'Error' |
| `css/cssom-view/scrollIntoView-fixed.html` | 0 / 4 |  |
| `css/cssom-view/scrollIntoView-horizontal-tb-writing-mode-and-rtl-direction.html` | 0 / 9 |  |
| `css/cssom-view/scrollIntoView-horizontal-tb-writing-mode.html` | 3 / 9 |  |
| `css/cssom-view/scrollIntoView-iframes.html` | 1 / 4 |  |
| `css/cssom-view/scrollIntoView-nearest-oversized-element.html` | 0 / 1 |  |
| `css/cssom-view/scrollIntoView-nested-scroller-partially-clipped-target.html` | 0 / 1 |  |
| `css/cssom-view/scrollIntoView-root-overflow-clip.html` | 1 / 2 |  |
| `css/cssom-view/scrollIntoView-scrollMargin.html` | 0 / 3 |  |
| `css/cssom-view/scrollIntoView-scrollPadding.html` | 0 / 3 |  |
| `css/cssom-view/scrollIntoView-scrolling-container.html` | 0 / 1 |  |
| `css/cssom-view/scrollIntoView-shadow.html` | 0 / 1 |  |
| `css/cssom-view/scrollIntoView-sideways-lr-writing-mode-and-rtl-direction.html` | 1 / 9 |  |
| `css/cssom-view/scrollIntoView-sideways-lr-writing-mode.html` | 0 / 9 |  |
| `css/cssom-view/scrollIntoView-sideways-rl-writing-mode-and-rtl-direction.html` | 0 / 9 |  |
| `css/cssom-view/scrollIntoView-sideways-rl-writing-mode.html` | 0 / 9 |  |
| `css/cssom-view/scrollIntoView-smooth.html` | 0 / 4 |  |
| `css/cssom-view/scrollIntoView-stuck.tentative.html` | 0 / 1 |  |
| `css/cssom-view/scrollIntoView-svg-container.html` | 4 / 8 |  |
| `css/cssom-view/scrollIntoView-svg-shape.html` | 0 / 3 |  |
| `css/cssom-view/scrollIntoView-vertical-lr-writing-mode-and-rtl-direction.html` | 0 / 9 |  |
| `css/cssom-view/scrollIntoView-vertical-lr-writing-mode.html` | 1 / 9 |  |
| `css/cssom-view/scrollIntoView-vertical-rl-writing-mode.html` | 0 / 9 |  |
| `css/cssom-view/scrollLeftTop.html` | 2 / 6 |  |
| `css/cssom-view/scrollParent-quirks-mode.html` | 0 / 1 |  |
| `css/cssom-view/scrollParent-shadow-tree.html` | 0 / 4 |  |
| `css/cssom-view/scrollParent.html` | 0 / 12 |  |
| `css/cssom-view/scrollTo-after-focusing-text-field.html` | 1 / 2 |  |
| `css/cssom-view/scrollWidthHeight-child-border-within-padding.tentative.html` | 0 / 5 |  |
| `css/cssom-view/scrollWidthHeight-flex-column-padding-001.html` | 0 / 2 |  |
| `css/cssom-view/scrollWidthHeight-negative-margin-002.html` | 80 / 200 |  |
| `css/cssom-view/scrollWidthHeight.xht` | 10 / 12 |  |
| `css/cssom-view/scrollWidthHeightWhenNotScrollable.xht` | 10 / 12 |  |
| `css/cssom-view/scrolling-quirks-vs-nonquirks.html` | 0 / 2 | harness: harness timeout exceeded |
| `css/cssom-view/scrollingElement.html` | 4 / 8 |  |
| `css/cssom-view/scrollintoview-containingblock-chain.html` | 0 / 1 |  |
| `css/cssom-view/scrollintoview-zero-height-item.html` | 0 / 1 |  |
| `css/cssom-view/scrollintoview.html` | 0 / 40 |  |
| `css/cssom-view/smooth-scroll-in-load-event.html` | 0 / 1 | harness: harness timeout exceeded |
| `css/cssom-view/smooth-scrollIntoView-with-smooth-fragment-scroll.html` | 0 / 2 | harness: harness timeout exceeded |
| `css/cssom-view/subpixel-sizes-and-offsets.tentative.html` | 12 / 15 |  |
| `css/cssom-view/table-client-props.html` | 11 / 15 |  |
| `css/cssom-view/table-offset-props.html` | 12 / 13 |  |
| `css/cssom-view/table-scroll-props.html` | 11 / 16 |  |
| `css/cssom-view/table-with-border-client-width-height.html` | 0 / 1 |  |
| `css/cssom-view/user-scroll-interrupts-smooth-scroll.html` | 2 / 3 |  |
| `css/cssom-view/visual-scrollIntoView-001.html` | 0 / 1 |  |
| `css/cssom-view/visual-scrollIntoView-002.html` | 0 / 1 |  |
| `css/cssom-view/visual-scrollIntoView-003.html` | 0 / 1 |  |
| `css/cssom-view/window-scroll-promise-interruption.html` | 0 / 4 |  |
| `css/cssom-view/window-scroll-promises.html` | 0 / 18 |  |
