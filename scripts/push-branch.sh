#!/bin/sh
# Publish the checked-out topic branch.
set -eu
cd "$(dirname "$0")/.."

branch=$(git symbolic-ref --quiet --short HEAD) || {
  echo "Check out a topic branch before pushing." >&2
  exit 1
}
case "$branch" in
  main|unified)
    echo "Publish a topic branch and open a pull request to main." >&2
    exit 1
    ;;
esac

exec git push --set-upstream -- "${1:-origin}" "HEAD:refs/heads/$branch"
