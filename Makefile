.PHONY: check fmt clippy test build ssr

check:
	npm run check
	npm run types:check
	npm run test:chatbot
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
