#!/bin/sh
# Uploads Arch package(s) to the Forgejo Arch registry (a pacman repository).
# https://forgejo.org/docs/latest/user/packages/arch/
#
# Usage: scripts/upload-arch.sh <file.pkg.tar.zst>...
# Env:   FORGEJO_USER, FORGEJO_TOKEN (token that may write packages), CI_FORGE_URL,
#        CI_REPO_OWNER, ARCH_REPO (repository name, default extra)
set -eu

if [ -z "${FORGEJO_TOKEN:-}" ]; then
  echo "No package token (forgejo_token): not uploading" >&2
  exit 1
fi

for FILE in "$@"; do
  echo "uploading $FILE"
  curl -fsS --fail-with-body -X PUT --user "$FORGEJO_USER:$FORGEJO_TOKEN" \
    --header "Content-Type: application/octet-stream" --data-binary "@$FILE" \
    "$CI_FORGE_URL/api/packages/$CI_REPO_OWNER/arch/${ARCH_REPO:-extra}"
done
