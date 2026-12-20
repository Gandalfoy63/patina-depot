#!/usr/bin/env bash
# Refreshes the committed .sqlx query data after a query or migration change.
# Usage: scripts/sqlx-prepare.sh [crate...]   (default: every crate with migrations)
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
crates=("$@")
if [[ ${#crates[@]} -eq 0 ]]; then
  for dir in "$root"/crates/*/migrations; do crates+=("$(basename "$(dirname "$dir")")"); done
fi

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

for crate in "${crates[@]}"; do
  dir="$root/crates/$crate"
  export DATABASE_URL="sqlite://$scratch/$crate.db"
  sqlx database create
  sqlx migrate run --source "$dir/migrations" >/dev/null
  (cd "$dir" && SQLX_OFFLINE=false cargo sqlx prepare -- --all-targets)
done
