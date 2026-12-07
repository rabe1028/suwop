#!/usr/bin/env bash
set -euo pipefail
COMMON_DIR="$(git rev-parse --path-format=absolute --git-common-dir)"

check_delegation() {
  local hooks=$1 hook content delegation_marker chain_marker
  for hook in pre-commit pre-push; do
    if [[ -f "$hooks/$hook" && -x "$hooks/$hook" ]]; then
      content="$(cat "$hooks/$hook")"
      delegation_marker="repo_hook=\"\$(git rev-parse --git-dir)/hooks/$hook\""
      chain_marker="exec \"\$repo_hook\" \"\$@\""
      if [[ "$content" == *"$delegation_marker"* && "$content" == *"$chain_marker"* ]]; then
        continue
      fi
    fi
    echo "Custom hooksPath $hooks preserved; configure explicit hook delegation first." >&2
    exit 1
  done
}

hook_shim() {
  cat <<SHIM
#!/bin/sh
root=\$(git rev-parse --show-toplevel) || exit 1
target="\$root/.githooks/$1"
if [ ! -f "\$target" ] || [ ! -x "\$target" ]; then
    printf 'Suwop hook missing or not executable: %s\n' "\$target" >&2
    exit 1
fi
exec "\$target" "\$@"
SHIM
}

install_hooks() {
  local entry worktree git_dir hooks hook path target
  local worktrees=() hook_dirs=() common_added=
  while IFS= read -r -d '' entry; do
    if [[ "$entry" == 'worktree '* ]]; then
      worktrees+=("${entry#worktree }")
    fi
  done
  for worktree in "${worktrees[@]}"; do
    [[ -e "$worktree/.git" ]] || continue
    [[ "$(git -C "$worktree" rev-parse --path-format=absolute --git-common-dir)" == "$COMMON_DIR" ]] || continue
    if git -C "$worktree" config --get core.hooksPath >/dev/null; then
      check_delegation "$(git -C "$worktree" rev-parse --path-format=absolute --git-path hooks)"
      git_dir="$(git -C "$worktree" rev-parse --absolute-git-dir)"
    else
      git_dir="$COMMON_DIR"
    fi
    if [[ "$git_dir" == "$COMMON_DIR" ]]; then
      [[ -z "$common_added" ]] || continue
      common_added=1
    fi
    hook_dirs+=("$git_dir/hooks")
  done
  if [[ ! ${hook_dirs[0]+found} ]]; then
    echo 'No checked-out Git worktrees found for hook installation.' >&2
    exit 1
  fi
  for hooks in "${hook_dirs[@]}"; do
    for hook in pre-commit pre-push; do
      path="$hooks/$hook"
      if [[ -L "$path" ]]; then
        target="$(readlink "$path")"
        for worktree in "${worktrees[@]}"; do
          if [[ "$target" == "$worktree/.githooks/$hook" ]]; then
            continue 2
          fi
        done
      elif [[ ! -e "$path" ]] || { [[ -f "$path" ]] && cmp -s "$path" <(hook_shim "$hook"); }; then
        continue
      fi
      echo "Existing $path preserved; install the repository hook manually." >&2
      exit 1
    done
  done
  for hooks in "${hook_dirs[@]}"; do
    mkdir -p "$hooks"
    for hook in pre-commit pre-push; do
      path="$hooks/$hook"
      if [[ -L "$path" ]]; then
        rm "$path"
      fi
      if [[ ! -e "$path" ]]; then
        (set -o noclobber; hook_shim "$hook" > "$path")
      fi
      if [[ ! -x "$path" ]]; then
        chmod +x "$path"
      fi
    done
  done
}

git worktree list --porcelain -z | install_hooks
