# Public Website Accessibility Review

## Scope and method

Review target: all public pages served by the local ActaZ app, against WCAG 2.1 Level A and AA success criteria. Reference: [W3C WCAG 2.1](https://www.w3.org/TR/WCAG21/).

Automated checks used axe-core in Chromium on all 15 public pages: home, office, practice-area index and all eight practice-area detail pages, booking, clients, contact, and privacy. It also covered the initial privacy notice, consent-rejected state, and open chatbot. The review checked WCAG 2.1 A/AA tags at a 320px viewport; all final scans reported zero axe violations and no document-level horizontal overflow. Earlier scans found and guided the fixes below.

Manual keyboard checks covered the skip link and its `main#conteudo` target, mobile navigation, contact detail scrolling, chatbot open/Escape/return focus, and the footer privacy-preferences flow. The preferences flow was checked with Google Maps withheld, allowed, and revoked: before consent no map iframe or Google Maps request appeared; after opt-in the iframe and request appeared; after revocation the iframe was removed. The preference choice now returns focus to its opener when that control remains on the page. Chromium contrast calculations checked the shared gold CTA.

## Changes

- Connected the LGPD consent checkbox to its error text with a stable input ID, `aria-describedby`, and an explicit label association.
- Added visible keyboard focus to the shared form submit button.
- Changed the gold CTA foreground to the existing dark ink token. The former white-on-gold pairing measured 3.18:1; dark ink on gold measures 5.47:1, meeting the 4.5:1 normal-text threshold.
- Removed the incorrect current-page navigation state from the privacy page. The inner-page hero now permits pages outside the primary navigation to render without marking another page current.
- Kept contact detail rows on one line as required by the design. Their horizontal scrolling is keyboard-focusable and has a visible focus ring; this local two-direction interaction can still limit WCAG 1.4.10 reflow conformance at narrow widths.
- Kept hover text at a readable dark color on sand backgrounds and used an underline for the hover affordance.

## Results and limits

These checks are evidence for the reviewed pages and states; they do not establish complete WCAG conformance. In particular, the required single-line contact detail rows create local horizontal scrolling at mobile widths and can prevent full conformance with WCAG 1.4.10. The keyboard, viewport, and contrast checks were limited to Chromium. Browser/screen-reader combinations, user testing, every server-side form error response, and embedded Google Maps contents still need manual review. Review again when public routes or shared components change.
