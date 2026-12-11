.PHONY: schema-diff check check-go tools-go fmt clippy test build ssr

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
GOLANGCI_LINT_VERSION = v2.16.0
GOVULNCHECK_VERSION = v1.11.0

tools-go:
	go install github.com/golangci/golangci-lint/v2/cmd/golangci-lint@$(GOLANGCI_LINT_VERSION)
	go install golang.org/x/vuln/cmd/govulncheck@$(GOVULNCHECK_VERSION)

# Proves the Go migrations still build the F0 snapshot (needs PostgreSQL with vector; see docs/migration/schema-diff.md).
schema-diff:
	scripts/migration/schema_diff.sh

# golangci-lint run also enforces gofmt (formatters.enable in .golangci.yml).
check-go:
	@scripts/guard-go-database.sh
	@sh scripts/test_guard_go_database.sh
	@if [ -z "$$DATABASE_URL" ]; then echo "NOTICE: DATABASE_URL is unset, so the database tests (database/migrations) are skipped"; fi
	python3 scripts/stylus-guard.py
	golangci-lint run
	go vet ./...
	govulncheck ./...
	go test -race ./...

fmt:
	cargo fmt
	npm run check:fix

test:
	cargo test
