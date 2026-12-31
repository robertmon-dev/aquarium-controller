#!/usr/bin/env bash
set -euo pipefail

version=${1:-}
if ! printf '%s' "$version" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+$'; then
  echo "release: pass VERSION=X.Y.Z" >&2
  exit 1
fi
tag=v$version
branch=release/$tag
kustomization=deploy/base/kustomization.yaml

git fetch -q origin main
if git ls-remote --exit-code --tags origin "refs/tags/$tag" >/dev/null; then
  echo "release: $tag already exists" >&2
  exit 1
fi

worktree=$(mktemp -d)
git worktree add -q -b "$branch" "$worktree" origin/main
trap 'git worktree remove --force "$worktree"; git branch -q -D "$branch"' EXIT

for image in iron-vox iron-guard aquarium-web; do
  sed -i "/name: ghcr.io\/robertmon-dev\/$image$/{n;s/newTag: .*/newTag: $tag/}" "$worktree/$kustomization"
done
if [ "$(grep -c "newTag: $tag$" "$worktree/$kustomization")" != 3 ]; then
  echo "release: could not pin all three images in $kustomization" >&2
  exit 1
fi

git -C "$worktree" commit -q -m "chore(release): $tag" -- "$kustomization"
git -C "$worktree" push -q origin "$branch"
gh pr create --base main --head "$branch" --title "chore(release): $tag" \
  --body "Merging this publishes the iron-vox, iron-guard and aquarium-web images as $tag and creates the $tag release on the merge commit."
