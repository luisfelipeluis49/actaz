.PHONY: check check-go fmt clippy test build ssr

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

# Go port (issue #258). The Rust `check` above stays the oracle until CUTOVER.
GO_FILES = find . \( -path ./node_modules -o -path ./target -o -path ./.git \) -prune -o -name '*.go' -print

check-go:
	python3 scripts/stylus-guard.py
	@out=$$($(GO_FILES) | xargs gofmt -l); test -z "$$out" || { echo "gofmt needed:"; echo "$$out"; exit 1; }
	golangci-lint run
	go vet ./...
	govulncheck ./...
	go test -race ./...
	npm run types:check
	npm run build

fmt:
	cargo fmt
	npm run check:fix

test:
	cargo test
