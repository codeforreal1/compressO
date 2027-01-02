.PHONY: help dev build release test test-compression check clippy i18n-check gallery fmt app dmg dmg.intel clean

help: ## Show available targets
	@grep -E '^[a-zA-Z_.-]+:.*?## ' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-10s\033[0m %s\n", $$1, $$2}'

dev: ## Run GPUI app in dev mode (com.compresso.dev)
	cargo run --locked --bin CompressO

build: ## Build debug binary
	cargo build --locked --workspace

release: ## Build optimized release binary (com.compresso.app)
	cargo build --locked --release --workspace

test: ## Run all workspace tests
	cargo test --locked --workspace

test-compression: ## Check compression with generated media and report measured sizes
	cargo test --locked --workspace compression_regression -- --nocapture

check: ## Cargo check
	cargo check --locked --workspace

clippy: ## Cargo clippy (warnings allowed)
	cargo clippy --locked --workspace

i18n-check: ## Verify GPUI i18n keys exist in all 16 locales
	node scripts/check-translations.mjs
	node scripts/check-i18n.mjs

gallery: ## Run dev component gallery (feature-gated; never in production)
	cargo run --locked --bin CompressO --features gallery -- --gallery

fmt: ## Format GPUI Rust sources
	cargo fmt

app: ## Build release macOS CompressO.app bundle (no DMG)
	node scripts/build-gpui-mac.mjs --no-dmg

dmg: ## Build release macOS CompressO.app bundle and .dmg installer
	node scripts/build-gpui-mac.mjs

dmg.intel: ## Build Intel (x86_64) macOS .app bundle and .dmg (cross-build)
	node scripts/build-gpui-mac.mjs --target x86_64-apple-darwin

clean: ## Clean Cargo build artifacts
	cargo clean
