# Institutional Website Design & Implementation Notes

## Figma Source of Truth

- **File:** Gammaro & Gonçalves – Site Institucional
- **URL:** https://www.figma.com/design/z2gTtWLnKpaiJVD2WhbQLc/Gammaro---Gon%C3%A7alves---Site-Institucional?node-id=0-1
- **File Key:** `z2gTtWLnKpaiJVD2WhbQLc` (Root Node `0-1`)

## Responsive Implementation Notes

- The desktop frames use a 1920-wide canvas. The Home photo overhang and the Practice Areas heading overlap scale with the desktop layout. Below the desktop breakpoint, both sections stack and their headings are centered.
- The Home hero, inner heroes, and CTA bands use the requested `1rem` lower corner radius. Figma specifies a `2.5rem` radius for these navy surfaces at the reference width. Photo masks keep their own radii.
- The inner hero and CTA copy uses a wider centered column on narrow screens to keep running text readable. The 375-wide fit-width previews are scaled views of the desktop frames. The implemented mobile layouts reflow to keep the text legible.
- Booking and Contact include the required LGPD consent above the submit button. This adds vertical space compared with the Figma forms. On narrow screens, form fields stack and their labels remain left-aligned above their controls.
- Accessibility review changed the foreground on the existing gold CTA from white to the existing dark ink token to meet WCAG 2.1 AA text contrast (measured 5.47:1). See [accessibility review](accessibility.md) for scope and verification limits.
- The public site omits testimonials and consultation prices. `/clientes` retains the site navigation and footer for the future portal. Contact offers Google Maps only after optional consent; see [accessibility review](accessibility.md) for state checks and limits.

## Implementation Status

The public site is implemented for `/`, `/escritorio`, `/atuacao` and its practice-area detail routes, `/agendamento`, `/clientes`, `/contato`, and `/privacidade`. The implementation includes SEO metadata, sitemap and robots routes, LGPD lead consent, the browser FAQ assistant, and optional Google Maps loading. The older M0 note that the home route was still a framework placeholder is superseded by this implementation.

See the [accessibility review](accessibility.md) for the browser audit scope, fixes, and remaining reflow limitation. Verification screenshots are maintained in [the design screenshots folder](screenshots/); visual review should cover 1440px, 768px, and 375px widths when refreshed.
