# ADR 0005: Brazilian Portuguese (pt-BR) Localization Strategy

- **Status:** Accepted
- **Date:** 2026-12-02

## Context

Code, comments, commits, ADRs, and issues are written in English, while all user-facing UI (institutional website and ERP) must be in Brazilian Portuguese (`pt-BR`) with `dd/MM/yyyy` dates, `America/Sao_Paulo` timezone, and `BRL` currency.

## Decision

`laravel-rust` 0.1.4 does not ship a full PHP-style `lang/` translation subsystem for Inertia React components. Therefore:
- **Backend (`src/support/i18n.rs`):** a lightweight typed translation/formatting helper for validation messages, flash notices, and `dd/MM/yyyy` / `BRL` formatting.
- **Frontend (`resources/js/i18n/pt-BR.ts`):** a typed `pt-BR` dictionary and `Intl.DateTimeFormat('pt-BR')` / `Intl.NumberFormat('pt-BR', { style: 'currency', currency: 'BRL' })` helpers consumed by all React pages and components.

## Consequences

- Keeps all user-facing copy centralized and type-checked by TypeScript.
- Leaves a clean seam to support multi-locale firms later if needed.
