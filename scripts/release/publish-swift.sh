#!/usr/bin/env bash
set -euo pipefail
umask 077
mkdir -p ~/.ssh
printf '%s\n' "$SWIFT_DIST_DEPLOY_KEY" > ~/.ssh/swift_dist_ed25519
unset SWIFT_DIST_DEPLOY_KEY
chmod 600 ~/.ssh/swift_dist_ed25519
ssh-keyscan -H github.com >> ~/.ssh/known_hosts
export GIT_SSH_COMMAND="ssh -i ~/.ssh/swift_dist_ed25519 -o IdentitiesOnly=yes"
remote=git@github.com:fewensa/allblue-swift.git
refs=$(git ls-remote "$remote")
if [[ -z "$refs" ]]; then
  git init --object-format=sha1 -b main swift-mirror
  git -C swift-mirror remote add origin "$remote"
else
  git clone --branch main "$remote" swift-mirror
fi
cd swift-mirror
# A repeated release must reproduce the tagged tree, even if main has advanced.
if git show-ref --verify --quiet "refs/tags/$VERSION"; then
  git checkout --detach "refs/tags/$VERSION"
fi
rsync -a --delete --exclude='/.git' --exclude='/.build' --exclude='/.swiftpm' ../swift-dist/ ./
git add -A
if git show-ref --verify --quiet "refs/tags/$VERSION"; then
  git diff --cached --exit-code
  exit 0
fi
if ! git diff --cached --quiet; then
  git -c user.name='github-actions[bot]' -c user.email='41898282+github-actions[bot]@users.noreply.github.com' commit -m "Release $VERSION"
fi
git tag "$VERSION"
git push --atomic origin main "refs/tags/$VERSION"
