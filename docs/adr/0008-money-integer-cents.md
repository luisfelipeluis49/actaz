# ADR 0008: Integer Cents for Monetary Values

- **Status:** Accepted
- **Date:** 2026-12-02

## Context

Legal billing (contracted fees, court-awarded succumbing fees, expenses, reimbursements, boleto/PIX charges, and AP/AR) cannot tolerate IEEE-754 floating-point rounding errors.

## Decision

All monetary amounts in PostgreSQL and Rust are stored as integer minor units (`BIGINT` / `i64` cents) paired with an explicit ISO 4217 currency code (`VARCHAR(3)`, default `"BRL"`), wrapped in a `Money` value object in `src/support/money.rs`. Floating-point types (`f32`/`f64`) are prohibited for currency.

## Consequences

- Exact arithmetic and clean BRL formatting (`R$ 1.234,56`) in both Rust and TypeScript.
