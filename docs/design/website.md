# Institutional Website Design & Implementation Notes

## Figma Source of Truth

- **File:** Gammaro & Gonçalves – Site Institucional
- **URL:** https://www.figma.com/design/z2gTtWLnKpaiJVD2WhbQLc/Gammaro---Gon%C3%A7alves---Site-Institucional?node-id=0-1
- **File Key:** `z2gTtWLnKpaiJVD2WhbQLc` (Root Node `0-1`)

## Responsive Implementation Notes

- The desktop frames use a 1920-wide canvas. The Home photo overhang and the Practice Areas heading overlap scale with the desktop layout. Below the desktop breakpoint, both sections stack and their headings are centered.
- The Home hero, inner heroes, and CTA bands use the requested `1rem` lower corner radius. Figma specifies a `2.5rem` radius for these navy surfaces at the reference width. Photo masks keep their own radii.
- The inner hero and CTA copy uses a wider centered column on narrow screens to keep running text readable. The 375-wide fit-width previews are scaled views of the desktop frames. The implemented mobile layouts reflow to keep the text legible.
- Booking and Contact include a sensitive-data notice and an optional opt-in before the message field. An optional newsletter opt-in and the required privacy acknowledgment appear above the submit button. The chatbot presents the same controls during triage. These elements add vertical space to the Figma forms for #112. On narrow screens, fields stack with left-aligned labels.
- **Figma deviations for #115:** Contact and Booking add a compact responsible name and OAB block above the fields. When intake is unavailable, a neutral message occupies the form area. The footer adds the same identity block above its lower divider when intake is available. The assistant keeps a triage and scheduling notice above the scrollable conversation, with the responsible name and OAB registrations before the first message. When unavailable, its panel shows only the availability notice and close control. The Privacy page displays the firm's configured revocation email and/or phone as links. These additions use the site's current fonts, colors, and spacing.
- **ERP additions for #115:** ADM navigation links Administrators to the public identity settings page. An amber checklist in the ERP shows missing publication requirements and links to the settings. The form uses existing ERP typography, surface colors, and validation treatment.
- Accessibility review changed the foreground on the existing gold CTA from white to the existing dark ink token to meet WCAG 2.1 AA text contrast (measured 5.47:1). See [accessibility review](accessibility.md) for scope and verification limits.
- The public site omits testimonials and consultation prices. `/clientes` retains the site navigation and footer for the future portal.
- **Decision (owner, 2026-12-02):** Contact loads the Google Maps embed for every visitor, with no opt-in. The privacy policy describes the embed, and a floating informational cookie notice with one "Entendi" button mentions the session cookie and Google's map cookies. The owner considers this sufficient and closed the topic; no further review is planned.
- Contact details keep the 4, 2, or 1 items-per-row grid and stay on one line wherever they fit. They wrap instead of scrolling when they don't: below about a 590px viewport, or when users enlarge text spacing (WCAG 2.1 SC 1.4.10 and 1.4.12). The suite number and postal code stay whole, and the e-mail breaks after `@` and before `.com.br`. The owner approved wrapping on 2026-12-02.
- Figma's inner-page heroes contain Lorem ipsum placeholders. At the owner's request, each page has its own pt-BR intro text (`heroText` in `content.ts`).
- Photos are served as WebP, at most 1920px on the longest side, instead of the 4096px Figma PNG exports (127 MB → 1.2 MB). Unused testimonial and map exports were dropped.
- Header navigation hover uses `--color-gold-on-navy` (#9e9566), slightly lighter than the Figma gold (#9a9162), to reach 4.53:1 contrast on navy.

## Implementation Status

The public site is implemented for `/`, `/escritorio`, `/atuacao` and its practice-area detail routes, `/agendamento`, `/clientes`, `/contato`, and `/privacidade`. The implementation includes SEO metadata, sitemap and robots routes, LGPD lead consent, the website assistant (Google Gemini answering from the site's content; see [ADR 0010](../adr/0010-website-assistant-gemini.md)), and the Google Maps embed. The older M0 note that the home route was still a framework placeholder is superseded by this implementation.

For performance, responses are compressed (gzip/brotli via `tower-http`), and hashed `/build/assets/` files are cached for a year. Web fonts load without blocking rendering (`display=swap`). Production should run with `INERTIA_SSR=true`; Lighthouse mobile performance is 90–99 with SSR on. SSR applies only to the public site; ERP, ADM, and login pages opt out with `.without_ssr()` and stay client-rendered.

See the [accessibility review](accessibility.md) for the audit scope, fixes, results, and limits on the conformance claim. Verification screenshots are maintained in [the design screenshots folder](screenshots/); they are captured at 1440, 768, and 375px. Responsive checks also covered 1920 and 1024px.

### Intake subject area (#40)

The contact and booking forms include an optional, labeled “Área do assunto” select above the sensitive-data notice. It uses the existing form spacing and defaults to “Não sei / outro”. Booking keeps its existing service selector. This is a functional addition to the Figma form layout.

### Chatbot intake contact details (#121)

The chatbot confirmation adds an optional phone field so visitors can provide a callback number for the team.
