# Rust/Cargo-gc and twig worktree commands for CompressO.
#
# This file is for local development only. Cargo work goes through cargo-gc
# (https://cargo-gc.leostera.dev) (`cargo gc`); new worktrees go through twig.
# Everything else — frontend, checks, tests, tool scripts — stays in package.json
# and runs with pnpm.
#
# Tauri builds use scripts/cargo-gc.sh as Tauri's Cargo runner. `tauri.dev` is
# deliberately absent: its --runner means "app binary", not Cargo, so it cannot
# use cargo-gc.
#
# GitHub Actions does not use this Makefile; it runs `pnpm tauri build` from
# package.json directly, so CI stays unchanged.

WORKTREE_BRANCH_GOAL := $(if $(filter worktree.new,$(firstword $(MAKECMDGOALS))),$(word 2,$(MAKECMDGOALS)))
BRANCH := $(or $(branch),$(WORKTREE_BRANCH_GOAL))

# `make worktree.new feat/x` works on GNU Make: feat/x becomes a second goal.
# Define that goal as a no-op so Make does not try to build it; the recipe
# reads it as the branch.
ifneq ($(WORKTREE_BRANCH_GOAL),)
$(eval $(WORKTREE_BRANCH_GOAL): ; @:)
endif

help:
	@echo "Tauri: make tauri.build | tauri.build.debug | tauri.build.mac"
	@echo "Rust:  make rust.check | rust.clippy | rust.test | rust.build | rust.build.release | rust.run"
	@echo "Worktree: make worktree.new feat/x (or branch=feat/x) [dest=../compressO-feat-x]"
	@echo "Space: make rust.gc | rust.gc.dry | rust.gc.unused"

# Create a lightweight twig worktree. The branch can be positional or
# `branch=`; `dest` defaults to ../compressO-<branch-with-slashes-as-dashes>.
worktree.new worktree twig.new:
	@test -n "$(BRANCH)" || { echo "usage: make worktree.new <branch> [dest=../compressO-<slug>]"; exit 1; }
	@git twig --version >/dev/null 2>&1 || { echo "git twig is not installed"; exit 1; }
	git twig new -b "$(BRANCH)" "$(if $(dest),$(dest),../compressO-$(subst /,-,$(BRANCH)))" HEAD

dev:
	pnpm vite:dev & pnpm exec tauri dev --config src-tauri/tauri.dev.conf.json; wait

tauri.dev:
	pnpm exec tauri dev --config src-tauri/tauri.dev.conf.json --runner "$$PWD/scripts/cargo-gc.sh"

tauri.build:
	pnpm exec tauri build --runner "$$PWD/scripts/cargo-gc.sh"

tauri.build.debug:
	pnpm exec tauri build --debug --config "$$PWD/src-tauri/tauri.dev.conf.json" --runner "$$PWD/scripts/cargo-gc.sh"

tauri.build.mac.arm64:
	pnpm exec tauri build --target aarch64-apple-darwin --runner "$$PWD/scripts/cargo-gc.sh"

tauri.build.mac.x64:
	pnpm exec tauri build --target x86_64-apple-darwin --runner "$$PWD/scripts/cargo-gc.sh"

tauri.build.mac: tauri.build.mac.arm64 tauri.build.mac.x64

rust.check:
	cd src-tauri && cargo gc check

rust.clippy:
	cd src-tauri && cargo gc clippy

rust.test:
	cd src-tauri && cargo gc test

rust.build:
	cd src-tauri && cargo gc build

rust.build.release:
	cd src-tauri && cargo gc build --release

rust.run:
	cd src-tauri && cargo gc run

rust.gc:
	cd src-tauri && cargo gc

rust.gc.dry:
	cd src-tauri && cargo gc --unused --dry-run

rust.gc.unused:
	cd src-tauri && cargo gc --unused

.PHONY: help tauri.build tauri.build.debug tauri.build.mac.arm64 tauri.build.mac.x64 tauri.build.mac \
	rust.check rust.clippy rust.test rust.build rust.build.release rust.run rust.gc rust.gc.dry rust.gc.unused \
	worktree.new worktree twig.new
