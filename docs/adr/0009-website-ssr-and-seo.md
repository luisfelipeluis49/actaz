# ADR 0009: Website Inertia SSR and SEO

- **Status:** Accepted
- **Date:** 2026-12-02

## Context

The firm's institutional website must be crawlable by search engines, render rich Open Graph previews, and expose structured legal metadata (`LegalService` / `Attorney` JSON-LD), while sharing the same React + Inertia stack as the ERP.

## Decision

Public website routes will use **Inertia SSR** (`INERTIA_SSR=true` in production, built via `npm run build:ssr` and served by Node on Laravel Cloud) with:
- Per-page `<title>`, `<meta name="description">`, Open Graph tags, and `<link rel="canonical">`
- JSON-LD structured data populated from the resolved `Firm` record
- Dynamic `/sitemap.xml` and `/robots.txt` routes served by the Rust binary

## Consequences

- Full SEO and social-sharing fidelity without maintaining a separate frontend app or static site generator.
- Requires keeping public React components SSR-safe (browser-only APIs like Transformers.js must initialize inside `useEffect`).
