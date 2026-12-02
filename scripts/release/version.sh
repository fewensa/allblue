#!/usr/bin/env bash
set -euo pipefail
cargo_ver=$(python3 -c 'import re; print(re.search(r"(?ms)^\[workspace\.package\].*?^version\s*=\s*\"([^\"]+)\"", open("rust/Cargo.toml").read()).group(1))')
semver_re='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$'
if [ "$EVENT_NAME" = "push" ]; then
  if ! [[ "$REF_NAME" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
    echo "Tag '$REF_NAME' is not a pure SemVer release tag (vMAJOR.MINOR.PATCH)." >&2
    exit 1
  fi
  version="${REF_NAME#v}"
  tag="$REF_NAME"
  dry_run="false"
else
  version="${INPUT_VERSION:-$cargo_ver}"
  if ! [[ "$version" =~ $semver_re ]]; then
    echo "Version '$version' is not valid MAJOR.MINOR.PATCH." >&2
    exit 1
  fi
  tag="v${version}"
  dry_run="${INPUT_DRY_RUN:-true}"
fi
if [ "$dry_run" != "true" ]; then
  if [[ "${GITHUB_REF}" != "refs/tags/$tag" ]] || ! git merge-base --is-ancestor HEAD origin/main; then
    echo "Live publication requires the release tag on main." >&2
    exit 1
  fi
fi
if [ "$version" != "$cargo_ver" ]; then
  echo "Release version '$version' does not match rust/Cargo.toml version '$cargo_ver'." >&2
  exit 1
fi
{
  echo "version=${version}"
  echo "tag=${tag}"
  echo "dry_run=${dry_run}"
} >> "$GITHUB_OUTPUT"
