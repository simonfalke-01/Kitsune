#!/bin/sh
set -eu

root=$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)
book=$(mktemp -d)
trap 'rm -rf "$book"' EXIT

mkdir "$book/src"
cp "$root/docs/book.toml" "$book/"
repository=https://github.com/simonfalke-01/Kitsune/blob/main
for chapter in "$root/docs/"*.md; do
    # Keep links between chapters relative. Send source links to the repository.
    sed -e 's@](\.\./web/openapi\.json)@](/api/openapi.json)@g' \
        -e "s@](\.\./@]($repository/@g" \
        -e "s@](\(plan/\|design/\|reference/\)@]($repository/docs/\1@g" \
        "$chapter" > "$book/src/${chapter##*/}"
done
node "$root/docs/generate-api-reference.mjs" "$root/web/openapi.json" "$book/src"
mdbook-mermaid install "$book"
mdbook build "$book" --dest-dir "$root/web/public/docs"
