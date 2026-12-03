# Public Website Accessibility Review

## Scope and method

Review target: all 15 public routes served by the local ActaZ app, against WCAG 2.1 Level A and AA success criteria. Reference: [W3C WCAG 2.1](https://www.w3.org/TR/WCAG21/). Routes: home, office, practice-area index and all eight practice-area detail pages, booking, clients, contact, and privacy.

Last verified on 2026-12-02 against a fresh debug build with production frontend assets, in Chromium (Playwright 1.65) with axe-core.

- **Automated scan:** axe-core with WCAG 2.1 A/AA tags at 320px and 1440px on every route. Also covered: the cookie notice at 320px and 1440px, the open chatbot at 320px, and Contact with the Google Maps iframe loaded, with axe scanning inside the frame. Result: zero violations.
- **Reflow (1.4.10):** every route at 320, 375, 768, 1024, 1440, and 1920px. No document-level horizontal overflow and no scrolling inside elements. The contact-detail grid was also swept from 960 to 1920px in 16px steps.
- **Text spacing (1.4.12):** WCAG spacing overrides on every route at 320px and 1440px. The contact details were also checked at 1024, 1280, 1600, and 1920px.
- **Lighthouse 12.8:** all 8 page types (one practice-area detail page standing in for all eight), mobile and desktop presets, with SSR on.
- **Contrast:** Calculated from theme tokens for text pairs that axe could not resolve over the hero images.
- **Forms:** server-side errors on Contact, Booking, and the chatbot lead form. Covered: empty submission, an invalid e-mail, missing LGPD consent, the honeypot, and a tripped rate limit. Checked: messages, `aria-invalid`, `aria-describedby`, focus after the response, live regions, and that typed data survives.
- **Keyboard:** the Google Maps iframe, the skip link, the cookie notice, the chatbot, and the contact details.
- **Assistive technology:** Chromium's accessibility tree via the DevTools protocol: role, accessible name, description, and the invalid and required states of the focused element. By owner decision, no screen reader was used.

## Changes

- Contact details stay on one line wherever they fit and wrap instead of scrolling when they don't: on narrow screens, or with user text spacing. The suite number and postal code stay whole, and the e-mail breaks after `@` and before `.com.br`. Rows no longer scroll, so they no longer need to be tab stops. The owner approved this; see [website notes](website.md).
- Validation messages for the Contact, Booking, and chatbot lead forms are in pt-BR (previously the framework's English defaults).
- After a validation error, focus moves to the first invalid field. Its label, pt-BR error (as the description), and invalid state are exposed. Previously focus fell to `<body>` because the submit button is disabled while sending.
- After a successful send or a rate-limited response, focus returns to the submit button.
- The success status region (`role="status"`) stays mounted, so assistive technology announces a message that arrives after a redirect.
- A rate-limited submission (429) keeps the visitor on the form with their data and shows a pt-BR `role="alert"` message. Previously the page was replaced by an English "429 Too Many Requests" screen.
- The shared Inertia error page shows pt-BR messages and titles (for example, "404 · Página não encontrada").
- Header navigation hover uses `gold-on-navy` (#9e9566, 4.53:1 on navy). Figma gold (#9a9162) measured 4.31:1 for 18px regular text.
- The footer and the privacy page's inline e-mail link break long words only when needed, so 1.4.12 spacing does not cause page-level overflow at 320px.
- Google Maps loads on Contact without an opt-in (owner decision). The consent banner became a floating informational cookie notice with a single "Entendi" button. It no longer shifts the page layout. See [website notes](website.md).
- The practice-area "Veja mais" link has screen-reader-only text ("sobre os especialistas do escritório"), giving it a descriptive name.
- Earlier fixes remain in place: the consent checkbox's error association, visible focus on the shared submit button, dark ink on the gold CTA (5.47:1), and no incorrect current-page state on the privacy page.

## Results

| Check | Result |
| --- | --- |
| axe WCAG 2.1 A/AA, 15 routes and the states above | Pass: zero violations |
| Lighthouse accessibility, best practices, SEO | 100 on every page, mobile and desktop |
| Lighthouse performance (SSR on) | Mobile 90–99, desktop 99–100 |
| 1.4.10 Reflow, 15 routes at 320–1920px | Pass: no horizontal scrolling at any tested width |
| 1.4.12 Text spacing | Pass: no overflow on any route at 320 or 1440px, or in the contact details at 1024–1920px |
| 1.4.3 Contrast | Pass for calculated pairs, including the nav hover at 4.53:1 and the footer hover at 4.93:1 |
| 3.3.1 / 3.3.2 / 4.1.2 Form errors and labels | Pass: pt-BR text, `aria-invalid`, error referenced as the description |
| 4.1.3 Status messages | Pass in the accessibility tree: persistent `role="status"` for success, `role="alert"` for rate limiting and chatbot errors, and the assistant conversation as a `role="log"` live region. Axe found no violations with a conversation open, at 320 and 1440px. |
| 2.1.1 / 2.1.2 Keyboard, map iframe | Pass: Tab enters the Google map, moves through its controls, and leaves to "Como chegar pelo Google Maps"; no trap. The iframe is titled. |
| 3.1.1 / 3.1.2 Language | Pass: `lang="pt-BR"`; the server-side messages users see are pt-BR |

## Limits on the conformance claim

Every automated check passes, and the manual checks found no failures in the reviewed routes and states. Known limits:

- By owner decision, no screen reader (NVDA, VoiceOver, TalkBack) was used. Names, roles, states, and live regions were checked in Chromium's accessibility tree.
- All checks ran in Chromium only. Firefox and Safari were not tested, nor were real devices or browser zoom (as opposed to viewport emulation).
- The Google Maps iframe is third-party content. axe found no violations inside it, and keyboard access in and out works.
- No user testing with people with disabilities.
- Lighthouse ran locally against a debug build. Production scores depend on the host, CDN, and network.

Review again when public routes or shared components change.
