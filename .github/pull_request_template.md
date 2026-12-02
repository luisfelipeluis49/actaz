## Linked Issue

Closes #

## Summary

<!-- Describe what this PR changes and why. -->

## Test Evidence

- [ ] `make check` passes locally (`cargo fmt --check`, `cargo clippy`, `cargo test`, `npm run check`, `npm run types:check`, `npm run build`)

## LGPD & Security Checklist

- [ ] Every tenant-owned query is scoped by `firm_id`
- [ ] Every new `#[laravel::input]` struct declares `#[validate(anyone)]`, `#[validate(authenticated)]`, or `authorize`
- [ ] Every model with user access has an explicit policy in `src/models/`
- [ ] No sealed-case data, court credentials, or PII logged or sent to unapproved external services
- [ ] No secrets in code, fixtures, or commits

## Screenshots (for UI changes)

<!-- Attach before/after screenshots or note Figma deviations if any. -->
