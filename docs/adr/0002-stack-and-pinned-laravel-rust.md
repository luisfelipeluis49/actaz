# ADR 0002: Stack and Pinned Laravel for Rust Version

- **Status:** Accepted
- **Date:** 2026-12-02

## Context

ActaZ serves an institutional website, a multi-tenant ERP (CRM, Law, ADM), background workers, and API endpoints. We want a single compiled Rust binary for predictable performance, strong type safety, and low operational overhead, paired with a productive full-stack React/TypeScript frontend.

## Decision

We adopt **Laravel for Rust (`laravel-rust`)** with **Inertia v3 + React 19 + TypeScript + Tailwind CSS v4 + Vite Plus**, backed by **PostgreSQL** (`database-postgres`), **Redis/Valkey** (`redis`), and **SQS** (`sqs` in production; database queue locally).

Because `laravel-rust` is a pre-1.0 beta:
- `Cargo.toml` pins the exact version: `laravel-rust = "=0.3.0"`. The current pin comes from the upgrade in [ADR 0074](0074-laravel-rust-0-3-0-upgrade.md).
- `Cargo.lock` is committed to version control.
- `rust-toolchain.toml` pins Rust `1.100.1`.
- Where `laravel-rust` lacks a capability, we wrap plain idiomatic Rust (`axum`, `tokio`, `sqlx`) behind small domain traits and document the workaround.

## Consequences

- Zero-downtime single-binary deployments on Laravel Cloud.
- Framework upgrades are explicit, isolated PRs verified by `make check`.
