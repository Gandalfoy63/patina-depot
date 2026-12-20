#!/usr/bin/env bash
# PostToolUse hook: formats the file Claude just edited.
set -euo pipefail

file=$(jq -r '.tool_input.file_path // empty')
if [[ -z "$file" || ! -f "$file" ]]; then
  exit 0
fi

cd "${CLAUDE_PROJECT_DIR:-.}"

case "$file" in
  *.rs)
    rustfmt --edition 2024 "$file"
    ;;
  *.ts | *.tsx | *.js | *.jsx | *.json | *.jsonc | *.css)
    pnpm exec biome format --write --no-errors-on-unmatched "$file" >/dev/null
    ;;
esac
