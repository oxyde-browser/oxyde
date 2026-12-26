#!/bin/sh
# Builds the project page into a folder that is ready to serve.
#
#   sh site/build.sh [FOLDER]      (default: _site)
#
# The name, repository and address come from site/site.conf. The figures are
# not copied by hand: they are read from conformance/, the benchmark report and
# Cargo.toml, then put in place of the {{…}} markers of index.html. If a figure
# can no longer be found (a report changed shape), the build fails rather than
# publish a wrong page.
#
# The reports are being translated from French to English, so each lookup
# accepts both wordings.

set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
dest=${1:-"$root/_site"}
. "$root/site/site.conf"

case $SITE_URL in
    https://*/) ;;
    *) echo "build.sh: SITE_URL must start with https:// and end with a slash" >&2; exit 1 ;;
esac

# Repository files the page reads or links to. If one is renamed, change it here.
TEST262=conformance/test262.md
WPT_DOM=conformance/wpt.md
WPT_HTML=conformance/wpt-html.md
WPT_CSS=conformance/wpt-css.md
WPT_ANIMATIONS=conformance/wpt-animations.md
WPT_URL=conformance/wpt-url.md
WPT_ENCODING=conformance/wpt-encoding.md
WPT_REFERENCE=conformance/wpt-reference.md
DOM_COVERAGE=conformance/dom.md
SITES=conformance/sites.md
CONFORMANCE=conformance/README.md
BENCHMARKS=docs/BANCS.md
ROADMAP=docs/FEUILLE-DE-ROUTE.md
JS_SPEED=bench/moteur-js.md
SHOT_MAIN=docs/fenetre-principale.png
SHOT_SCRIPTED=docs/page-scriptee.png
SHOT_NEW_TAB=docs/nouvel-onglet.png

fail() {
    echo "build.sh: $1" >&2
    exit 1
}

# First "a / b", "a passed out of b" (or its French form) that follows one of
# the given labels, in a file. Labels are separated by "|". Prints "a b".
pair() {
    file=$root/$1
    labels=$2
    rank=${3:-1}
    [ -f "$file" ] || fail "missing file: $1"
    result=$(awk -v labels="$labels" -v rank="$rank" '
        BEGIN { n = split(labels, label, "|") }
        {
            for (i = 1; i <= n; i++) {
                at = index($0, label[i])
                if (!at) continue
                rest = substr($0, at + length(label[i]))
                if (match(rest, /[0-9]+ *(\/|passed out of|members available out of|réussis sur|membres disponibles sur) *[0-9]+/)) {
                    seen++
                    if (seen == rank) {
                        found = substr(rest, RSTART, RLENGTH)
                        gsub(/[^0-9]+/, " ", found)
                        print found
                        exit
                    }
                }
                break
            }
        }' "$file")
    [ -n "$result" ] || fail "figure not found in $1 (labels: $labels)"
    echo "$result"
}

# Whole number with thousands separators: 48357 -> 48,357.
thousands() {
    echo "$1" | awk '{
        n = $1; s = ""
        while (length(n) > 3) { s = "," substr(n, length(n) - 2) s; n = substr(n, 1, length(n) - 3) }
        print n s
    }'
}

# A date in words: 2026-11-11, "11 novembre 2026" or "11 November 2026"
# all become "11 November 2026".
date_words() {
    echo "$1" | awk '{
        split("January February March April May June July August September October November December", en, " ")
        split("janvier février mars avril mai juin juillet août septembre octobre novembre décembre", fr, " ")
        if (split($0, iso, "-") == 3) { print (iso[3] + 0) " " en[iso[2] + 0] " " iso[1]; exit }
        if (NF == 3) {
            for (m = 1; m <= 12; m++) if ($2 == fr[m] || $2 == en[m]) { print ($1 + 0) " " en[m] " " $3; exit }
        }
        print $0
    }'
}

rules=$(mktemp)
trap 'rm -f "$rules"' EXIT

rule() {
    # Values contain neither "|" nor "&".
    printf 's|{{%s}}|%s|g\n' "$1" "$2" >> "$rules"
}

# A "passed / total" measure: markers KEY_PASSED, KEY_TOTAL, KEY_PCT (one
# decimal, also used as the width of the gauge).
measure() {
    key=$1
    set -- $2
    rule "${key}_PASSED" "$(thousands "$1")"
    rule "${key}_TOTAL" "$(thousands "$2")"
    rule "${key}_PCT" "$(awk -v a="$1" -v b="$2" 'BEGIN { printf "%.1f", 100 * a / b }')"
}

rule NAME "$NAME"
rule REPO "$REPO"
rule REPO_FOLDER "${REPO##*/}"
rule REPO_URL "https://github.com/$REPO"
rule FILES "https://github.com/$REPO/blob/$BRANCH"
rule SITE_URL "$SITE_URL"

for name in TEST262 WPT_DOM WPT_HTML WPT_CSS WPT_ANIMATIONS WPT_URL WPT_ENCODING WPT_REFERENCE \
    DOM_COVERAGE SITES CONFORMANCE BENCHMARKS ROADMAP JS_SPEED SHOT_MAIN SHOT_SCRIPTED SHOT_NEW_TAB; do
    eval "path=\$$name"
    [ -f "$root/$path" ] || fail "missing file: $path (see the list at the top of build.sh)"
    rule "FILE_$name" "$path"
done

version=$(awk -F'"' '/^version *=/ { print $2; exit }' "$root/Cargo.toml")
rust=$(awk -F'"' '/^rust-version *=/ { print $2; exit }' "$root/Cargo.toml")
[ -n "$version" ] && [ -n "$rust" ] || fail "version not found in Cargo.toml"
rule VERSION "$version"
rule RUST "$rust"
crates=$(find "$root/crates" -mindepth 1 -maxdepth 1 -type d | wc -l | tr -d ' ')
# Crates that lift the ban on `unsafe` to call the operating system.
lifted=$(grep -l 'unsafe_code *= *"deny"' "$root"/crates/*/Cargo.toml | wc -l | tr -d ' ')
rule CRATES "$crates"
rule SAFE_CRATES "$((crates - lifted))"

full_files='fully passing files:|fichiers entièrement réussis :'
measure T262 "$(pair $TEST262 'Total:|Total :')"
measure DOM "$(pair $WPT_DOM "$full_files")"
measure HTML "$(pair $WPT_HTML "$full_files")"
measure CSS "$(pair $WPT_CSS "$full_files")"
measure ANIM "$(pair $WPT_ANIMATIONS "$full_files")"
measure URL "$(pair $WPT_URL "$full_files")"
measure ENC "$(pair $WPT_ENCODING "$full_files")"
measure REF "$(pair $WPT_REFERENCE 'Tests passed:|Tests réussis :')"
measure IDL "$(pair $DOM_COVERAGE 'Total:|Total :')"
measure TLS "$(pair $BENCHMARKS '**' 1)"
measure PRIVACY "$(pair $BENCHMARKS '**' 2)"

# Reference sites: last column of the "readable" row and of the table header.
sites=$(awk -F'|' '/^\| (readable|lisible) \|/ { gsub(/ /, "", $(NF - 1)); print $(NF - 1); exit }' "$root/$SITES")
sites_date=$(awk -F'|' '/^\| \| (Start|Départ)/ { d = $(NF - 1); sub(/^ +/, "", d); sub(/ +$/, "", d); print d; exit }' "$root/$SITES")
[ -n "$sites" ] && [ -n "$sites_date" ] || fail "readable sites not found in $SITES"
measure SITES "$sites 50"
rule SITES_DATE "$(date_words "$sites_date")"

bench_date=$(sed -n 's/.*`rutilium-bench` [a-z]* \([0-9]\{4\}-[0-9][0-9]-[0-9][0-9]\).*/\1/p' "$root/$BENCHMARKS" | head -n 1)
[ -n "$bench_date" ] || fail "date not found in $BENCHMARKS"
rule BENCH_DATE "$(date_words "$bench_date")"

commit=$(git -C "$root" rev-parse --short HEAD 2>/dev/null || echo "unknown")
day=$(git -C "$root" log -1 --format=%cs 2>/dev/null || echo "unknown date")
rule COMMIT "$commit"
rule COMMIT_DATE "$(date_words "$day")"

rm -rf "$dest"
mkdir -p "$dest/screenshots" "$dest/fonts"
sed -f "$rules" "$root/site/index.html" > "$dest/index.html"
cp "$root/site/style.css" "$root/site/favicon.svg" "$root/site/favicon.ico" "$root/site/apple-touch-icon.png" "$dest/"
cp "$root"/site/fonts/* "$dest/fonts/"
cp "$root/$SHOT_MAIN" "$dest/screenshots/main-window.png"
cp "$root/$SHOT_SCRIPTED" "$dest/screenshots/scripted-page.png"
cp "$root/$SHOT_NEW_TAB" "$dest/screenshots/new-tab.png"
: > "$dest/.nojekyll"

# Search engines: the page may be indexed, and the sitemap names its one address.
printf 'User-agent: *\nAllow: /\n\nSitemap: %ssitemap.xml\n' "$SITE_URL" > "$dest/robots.txt"
lastmod=$(git -C "$root" log -1 --format=%cs 2>/dev/null || true)
{
    printf '<?xml version="1.0" encoding="UTF-8"?>\n'
    printf '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n'
    printf '  <url>\n    <loc>%s</loc>\n' "$SITE_URL"
    [ -z "$lastmod" ] || printf '    <lastmod>%s</lastmod>\n' "$lastmod"
    printf '  </url>\n</urlset>\n'
} > "$dest/sitemap.xml"

if grep -n '{{' "$dest/index.html" >&2; then
    fail "markers left in index.html (lines above)"
fi

echo "Page built in $dest"
