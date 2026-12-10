.PHONY: check fmt clippy test build ssr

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
