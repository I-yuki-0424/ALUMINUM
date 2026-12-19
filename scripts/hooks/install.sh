#!/usr/bin/env bash
# Sets core.hooksPath to scripts/hooks in the shared repo config, so every worktree runs the pre-push hook (plan 104 t2).
# Run once per clone; relative path, so it resolves inside each worktree.
set -euo pipefail
cd "$(dirname "$0")/../.."
git config core.hooksPath scripts/hooks
echo "core.hooksPath = $(git config core.hooksPath)"
