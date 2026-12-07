#!/bin/sh
# Which system libraries a program links, against the list in tools/frameworks.txt: tools/frameworks.sh [PROGRAM or Pounce.app [LIST]]
# (LIST: what this one program may link besides)
# Prints what is linked; fails when something is linked that is not in the list.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
bin=${1:-$here/../out/Pounce.app}
[ -d "$bin" ] && bin=$bin/Contents/MacOS/$(basename "$bin" .app | tr '[:upper:]' '[:lower:]')
[ -f "$bin" ] || { echo "frameworks: no program at $bin" >&2; exit 2; }
# /System/Library/Frameworks/AppKit.framework/Versions/C/AppKit → AppKit, /usr/lib/libiconv.2.dylib → libiconv, anything else as it is
linked=$(otool -L "$bin" | tail -n +2 | awk '{
    n = split($1, p, "/"); l = $1
    if (n == 8 && $1 ~ /^\/System\/Library\/Frameworks\// && p[5] == p[8] ".framework") l = p[8]
    if (n == 4 && $1 ~ /^\/usr\/lib\/lib/) { l = p[4]; sub(/\..*/, "", l) }
    print l
}' | sort -u)
[ -n "$linked" ] || { echo "frameworks: otool says nothing about $bin" >&2; exit 2; }
bad=0
for l in $linked; do
    if ! awk -v l="$l" '$1 == l { f = 1 } END { exit !f }' "$here/frameworks.txt" ${2:+"$2"}; then
        echo "frameworks: $l is linked and not in tools/frameworks.txt" >&2
        bad=1
    fi
done
[ $bad = 0 ] || {
    echo "frameworks: if code uses it, add it there with what uses it; else find the crate whose features bring it in: cargo tree -e features -i objc2-NAME" >&2
    exit 1
}
echo $linked
