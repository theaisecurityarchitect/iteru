#!/bin/bash
# Development only: builds an image with the five programs, each from the
# commit that is checked out next to this project. Changes that are not
# committed are left out.
#
#   evals/container/build.sh alone     the programs on a bare Alpine
#   evals/container/build.sh test      on djehuti:shell, which has to be there
set -euo pipefail
target=${1:?alone or test}
here=$(cd "$(dirname "$0")" && pwd)
projects=$(cd "$here/../../.." && pwd)
lock=/tmp/djehuti-docker.lock
# One build at a time: the machine Docker runs in is small and shared.
mkdir "$lock" 2>/dev/null || { echo "in use: $(cat "$lock/owner" 2>/dev/null)" >&2; exit 1; }
context=$(mktemp -d)
trap 'rm -rf "$lock" "$context"' EXIT
echo "iteru evals/container, pid $$" > "$lock/owner"
for p in medu hieratic heseb kheru iteru; do
  mkdir -p "$context/src/$p"
  git -C "$projects/$p" archive HEAD | tar -x -C "$context/src/$p"
  # Its history without what else is kept in the repository, such as refs of tools.
  git clone --quiet --bare --single-branch --no-tags "file://$projects/$p" "$context/git/$p"
  echo "$p $(git -C "$projects/$p" rev-parse HEAD)" >> "$context/commits.txt"
done
cat "$context/commits.txt"
docker build --progress plain --build-arg "PROJECTS=$projects" -f "$here/Dockerfile" --target "$target" -t "iteru-evals:$target" "$context"
