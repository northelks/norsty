#!/bin/sh
# Prepares the public repository (public action 1 of the plan; the user runs it and
# pushes). A fresh history from the current tree, so nothing private that ever lived in the
# history can come along: only files tracked by git now, minus the local-only folders, after
# a gitleaks scan of the result.
#
#   tools/make-public.sh ../norsty-public
set -eu
out=${1:?usage: tools/make-public.sh <empty folder>}
root=$(git rev-parse --show-toplevel)
[ -e "$out" ] && [ -n "$(ls -A "$out" 2>/dev/null)" ] && { echo "$out is not empty"; exit 1; }
mkdir -p "$out"
cd "$root"
# Tracked files only; the local-only folders never are, but say it once more.
git ls-files -z | grep -zv -E '^(data|_books|_trailcatch|tutor)/|(^|/)\.env$' | xargs -0 -I{} sh -c 'mkdir -p "$1/$(dirname "$2")" && cp -p "$2" "$1/$2"' _ "$out" {}
cd "$out"
git init -q -b main
git add -A
git -c user.name="Norsty" -c user.email="hello@norsty.org" commit -q -m "Norsty 0.1: the language, the CLI, the Market on history"
gitleaks git --redact --no-banner . && echo "ready: $out (review, then add the GitHub remote and push)"
