#!/bin/sh
# Assemble la page projet dans un dossier prêt à être servi.
#
#   sh site/assembler.sh [DOSSIER]      (par défaut : _site)
#
# Le nom, le dépôt et l'adresse viennent de site/site.conf. Les chiffres ne sont
# pas recopiés à la main : ils sont lus dans conformance/, docs/BANCS.md et
# Cargo.toml, puis mis à la place des repères {{…}} de index.html. Si un chiffre
# n'est plus trouvé (un rapport a changé de forme), l'assemblage échoue plutôt
# que de publier une page fausse.

set -eu

racine=$(cd "$(dirname "$0")/.." && pwd)
dest=${1:-"$racine/_site"}
. "$racine/site/site.conf"

echec() {
    echo "assembler.sh : $1" >&2
    exit 1
}

# Premier « a / b » ou « a réussis sur b » qui suit un motif, dans un fichier.
# Écrit « a b ».
paire() {
    fichier=$racine/$1
    motif=$2
    rang=${3:-1}
    [ -f "$fichier" ] || echec "fichier absent : $1"
    resultat=$(awk -v motif="$motif" -v rang="$rang" '
        index($0, motif) {
            ligne = substr($0, index($0, motif) + length(motif))
            if (match(ligne, /[0-9]+ *(\/|réussis sur|membres disponibles sur) *[0-9]+/)) {
                vu++
                if (vu == rang) {
                    trouve = substr(ligne, RSTART, RLENGTH)
                    gsub(/[^0-9]+/, " ", trouve)
                    print trouve
                    exit
                }
            }
        }' "$fichier")
    [ -n "$resultat" ] || echec "chiffre introuvable dans $1 (motif « $motif »)"
    echo "$resultat"
}

# Nombre entier à la française : 48357 -> 48 357 (espace fine insécable).
milliers() {
    echo "$1" | awk '{
        n = $1; s = ""
        while (length(n) > 3) { s = "\342\200\257" substr(n, length(n) - 2) s; n = substr(n, 1, length(n) - 3) }
        print n s
    }'
}

# Date à la française : 2026-11-11 -> 11 novembre 2026.
jour_fr() {
    echo "$1" | awk -F- '{
        split("janvier février mars avril mai juin juillet août septembre octobre novembre décembre", mois, " ")
        if (NF != 3) { print $0; exit }
        j = $3 + 0
        print (j == 1 ? "1er" : j) " " mois[$2 + 0] " " $1
    }'
}

regles=$(mktemp)
trap 'rm -f "$regles"' EXIT

regle() {
    # Les valeurs ne contiennent ni « | » ni « & ».
    printf 's|{{%s}}|%s|g\n' "$1" "$2" >> "$regles"
}

# Une mesure « réussis / total » : repères CLE_OK, CLE_TOTAL, CLE_PCT (48,3)
# et CLE_BARRE (48.3, pour la largeur du trait).
mesure() {
    cle=$1
    set -- $2
    regle "${cle}_OK" "$(milliers "$1")"
    regle "${cle}_TOTAL" "$(milliers "$2")"
    regle "${cle}_BARRE" "$(awk -v a="$1" -v b="$2" 'BEGIN { printf "%.1f", 100 * a / b }')"
    regle "${cle}_PCT" "$(awk -v a="$1" -v b="$2" 'BEGIN { p = sprintf("%.1f", 100 * a / b); sub(/\./, ",", p); print p }')"
    regle "${cle}_RESTE" "$(milliers $(($2 - $1)))"
}

regle NOM "$NOM"
regle DEPOT "$DEPOT"
regle DEPOT_DOSSIER "${DEPOT##*/}"
regle DEPOT_URL "https://github.com/$DEPOT"
regle FICHIERS "https://github.com/$DEPOT/blob/$BRANCHE"
regle ADRESSE_SITE "$ADRESSE_SITE"

version=$(awk -F'"' '/^version *=/ { print $2; exit }' "$racine/Cargo.toml")
rust=$(awk -F'"' '/^rust-version *=/ { print $2; exit }' "$racine/Cargo.toml")
[ -n "$version" ] && [ -n "$rust" ] || echec "version introuvable dans Cargo.toml"
regle VERSION "$version"
regle RUST "$rust"
crates=$(find "$racine/crates" -mindepth 1 -maxdepth 1 -type d | wc -l | tr -d ' ')
# Crates qui lèvent l'interdiction de `unsafe` pour appeler le système.
leves=$(grep -l 'unsafe_code *= *"deny"' "$racine"/crates/*/Cargo.toml | wc -l | tr -d ' ')
regle CRATES "$crates"
regle CRATES_SURS "$((crates - leves))"

mesure T262 "$(paire conformance/test262.md 'Total :')"
mesure DOM "$(paire conformance/wpt.md 'fichiers entièrement réussis :')"
mesure HTML "$(paire conformance/wpt-html.md 'fichiers entièrement réussis :')"
mesure CSS "$(paire conformance/wpt-css.md 'fichiers entièrement réussis :')"
mesure ANIM "$(paire conformance/wpt-animations.md 'fichiers entièrement réussis :')"
mesure URL "$(paire conformance/wpt-url.md 'fichiers entièrement réussis :')"
mesure ENC "$(paire conformance/wpt-encoding.md 'fichiers entièrement réussis :')"
mesure REF "$(paire conformance/wpt-reference.md 'Tests réussis :')"
mesure IDL "$(paire conformance/dom.md 'Total :')"
mesure TLS "$(paire docs/BANCS.md '**' 1)"
mesure VIE "$(paire docs/BANCS.md '**' 2)"

# Sites de référence : dernière colonne de la ligne « lisible » et de l'en-tête.
sites=$(awk -F'|' '/^\| lisible \|/ { gsub(/ /, "", $(NF - 1)); print $(NF - 1); exit }' "$racine/conformance/sites.md")
sites_date=$(awk -F'|' '/^\| \| Départ/ { d = $(NF - 1); sub(/^ +/, "", d); sub(/ +$/, "", d); print d; exit }' "$racine/conformance/sites.md")
[ -n "$sites" ] && [ -n "$sites_date" ] || echec "sites lisibles introuvables dans conformance/sites.md"
mesure SITES "$sites 50"
regle SITES_DATE "$sites_date"

bancs_date=$(sed -n 's/.*`rutilium-bench` le \([0-9-]*\).*/\1/p' "$racine/docs/BANCS.md" | head -n 1)
[ -n "$bancs_date" ] || echec "date introuvable dans docs/BANCS.md"
regle BANCS_DATE "$(jour_fr "$bancs_date")"

commit=$(git -C "$racine" rev-parse --short HEAD 2>/dev/null || echo "inconnu")
jour=$(git -C "$racine" log -1 --format=%cs 2>/dev/null || echo "date inconnue")
regle COMMIT "$commit"
regle COMMIT_DATE "$(jour_fr "$jour")"

rm -rf "$dest"
mkdir -p "$dest/captures" "$dest/polices"
sed -f "$regles" "$racine/site/index.html" > "$dest/index.html"
cp "$racine/site/style.css" "$racine/site/favicon.svg" "$racine/site/favicon.ico" "$racine/site/apple-touch-icon.png" "$dest/"
cp "$racine"/site/polices/* "$dest/polices/"
cp "$racine/docs/fenetre-principale.png" "$racine/docs/page-scriptee.png" "$racine/docs/nouvel-onglet.png" "$dest/captures/"
: > "$dest/.nojekyll"

if grep -n '{{' "$dest/index.html" >&2; then
    echec "repères non remplacés dans index.html (lignes ci-dessus)"
fi

echo "Page assemblée dans $dest"
