#!/bin/sh
# T3 Code custom worktree layout: create this thread's checkout with twig.
# T3 runs this in the project folder and passes the exact path and branch.
set -eu

: "${T3_PROJECT_ROOT:?T3_PROJECT_ROOT is not set}"
: "${T3_WORKTREE_PROJECT_PATH:?T3_WORKTREE_PROJECT_PATH is not set}"
: "${T3_WORKTREE_BRANCH:?T3_WORKTREE_BRANCH is not set}"

project_root=$T3_PROJECT_ROOT
path=$T3_WORKTREE_PROJECT_PATH
branch=$T3_WORKTREE_BRANCH
base=${T3_WORKTREE_BASE:-HEAD}

# T3 may re-run create after the folder goes missing; do nothing if it is there.
if [ -e "$path/.git" ]; then
  exit 0
fi

# T3 hands over an empty root. git worktree add must create the final path.
if [ -d "$path" ] && [ -z "$(ls -A "$path")" ]; then
  rmdir "$path"
fi

mkdir -p "$(dirname "$path")"

cd "$project_root"

# Clear registrations for worktrees whose folders disappeared.
git worktree prune

if git show-ref --verify --quiet "refs/heads/$branch"; then
  # Re-use the branch on a re-run; twig falls back to git if it cannot share.
  git twig new "$path" "$branch"
else
  git twig new -b "$branch" "$path" "$base"
fi
