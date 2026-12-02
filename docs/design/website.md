# Institutional Website Design & Implementation Notes

## Figma Source of Truth

- **File:** Gammaro & Gonçalves – Site Institucional
- **URL:** https://www.figma.com/design/z2gTtWLnKpaiJVD2WhbQLc/Gammaro---Gon%C3%A7alves---Site-Institucional?node-id=0-1
- **File Key:** `z2gTtWLnKpaiJVD2WhbQLc` (Root Node `0-1`)

## Status in M0 (Foundation Session)

**Blocked / Deferred (No Design Invented):**
During the M0 foundation session, the **Figma MCP server was not connected** in the execution environment (no Figma MCP tools were exposed to inspect frames, extract design tokens, or export assets).

Per Section 3.1.1 of the project specification:
> *"If the Figma MCP is not available or the file isn't accessible, stop the website work immediately, say so clearly in the final report, and continue with the other sections — do not invent a design."*

Accordingly:
- No speculative website design or copy was invented.
- The root `/` route currently retains the framework placeholder until the Figma MCP session is connected and the M0 Institutional Website issue is completed.
- The database schema, `Firm` model, and `Gammaro & Gonçalves` seeder (including `faq_items` JSON) are already in place so the website can be built directly from Figma without schema rework.

## Next Steps (Once Figma MCP Is Connected)

1. Inspect all desktop/tablet/mobile frames in `z2gTtWLnKpaiJVD2WhbQLc`.
2. Extract color, typography, spacing, radius, and shadow tokens into `resources/css/app.css` (`@theme`).
3. Export images/logos into `resources/images/`.
4. Build `resources/js/pages/Site/` and `resources/js/components/site/` with Inertia SSR, SEO (`sitemap.xml`, `robots.txt`, JSON-LD), contact form (`website_form`), Transformers.js chatbot (`website_chatbot`), and LGPD privacy/cookie pages.
5. Capture verification screenshots at `1440px`, `768px`, and `375px` into `docs/design/screenshots/`.
