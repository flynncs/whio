#!/usr/bin/env bash
# regenerates the web api contract and the typescript types the web app uses.
#   tools/generate-web-api-contract.sh          rewrite both
#   tools/generate-web-api-contract.sh --check  fail if the types are stale
# the contract itself is checked by a unit test (http::openapi in whio-api).

set -euo pipefail

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
contract="$repo_root/contracts/whio-api-v1.openapi.json"
types="$repo_root/apps/web/src/api/schema.d.ts"
openapi_typescript="openapi-typescript@7.13.0"
mode="${1:-generate}"

case "$mode" in
  generate | --check) ;;
  *)
    printf 'usage: %s [--check]\n' "$0" >&2
    exit 2
    ;;
esac

if [[ "$mode" == "generate" ]]; then
  WHIO_UPDATE_CONTRACT=1 cargo test --quiet --manifest-path "$repo_root/Cargo.toml" \
    -p whio-api --lib http::openapi
fi

staging="$(mktemp "${TMPDIR:-/tmp}/whio-web-api.XXXXXX.d.ts")"
trap 'rm -f "$staging"' EXIT

npx --yes "$openapi_typescript" "$contract" --output "$staging" >/dev/null

if [[ "$mode" == "--check" ]]; then
  if ! diff -u "$types" "$staging"; then
    printf '%s\n' 'apps/web/src/api/schema.d.ts is out of date. run tools/generate-web-api-contract.sh' >&2
    exit 1
  fi
  printf '%s\n' 'web api types are up to date.'
  exit 0
fi

mkdir -p "$(dirname "$types")"
cp "$staging" "$types"
printf 'generated %s\n' "${types#"$repo_root"/}"
