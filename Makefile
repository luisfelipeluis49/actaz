.PHONY: check fmt clippy test build ssr dev-build dev-test dev-run release

check:
	python3 scripts/stylus-guard.py
	python3 -m unittest discover -s scripts -p 'test_*.py'
	npm run check
	npm run types:check
	npm run test:js
	npm run build
	npm run build:ssr
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings
	cargo test

fmt:
	cargo fmt
	npm run check:fix

test:
	cargo test

# Dev builds use Cranelift (nightly, fast codegen). Releases use LLVM on the pinned stable toolchain.
# Install once: rustup toolchain install nightly-2026-11-13 --component rustc-codegen-cranelift-preview
CRANELIFT = cargo +nightly-2026-11-13 --config .cargo/cranelift.toml

dev-build:
	$(CRANELIFT) build

dev-test:
	$(CRANELIFT) test

dev-run:
	$(CRANELIFT) run

# Official build (LLVM). Run it at each milestone, or let release.yml do it on a milestone-* tag.
release:
	cargo test --locked
	cargo build --release --locked
