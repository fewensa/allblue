#!/usr/bin/env bash
set -euo pipefail

umask 077
ssh_dir=$(mktemp -d)
trap 'rm -f -- "$ssh_dir/key" "$ssh_dir/known_hosts"; rmdir -- "$ssh_dir"' EXIT
printf '%s\n' "${ALLBLUE_RELEASE_DEPLOY_KEY:?Missing release mirror deploy key}" > "$ssh_dir/key"
unset ALLBLUE_RELEASE_DEPLOY_KEY
# GitHub's published Ed25519 host key.
printf '%s\n' 'github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl' > "$ssh_dir/known_hosts"
export GIT_SSH_COMMAND="ssh -i '$ssh_dir/key' -o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile='$ssh_dir/known_hosts'"
"$@"
