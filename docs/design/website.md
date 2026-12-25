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
- Figma's inner-page heroes contain Lorem ipsum placeholders. At the owner's request, each page has its own pt-BR intro text (`demoHeroText` in `components/site/demo/content.ts`, or in the shared page).
- **Only the demo firm has the Figma design (#495, [ADR 0091](../adr/0091-own-public-website.md)).** Home, Office, Practice Areas and Practice Area have neutral versions for all other firms (`Site/Firm/*`): the same type scale, colours, hero and footer, but no photos, no slogans and no invented text. Titles are in sentence case. The mark is the firm's logo or its initials.
- **Changes on the demo firm for #495:** `/clientes` now links to the client portal instead of staying empty. The booking form also offers "Outro assunto". The privacy notice no longer says that fonts come from Bunny Fonts, which stopped with ADR 0059.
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

## ActaZ Marketing Website (#210)

ActaZ's own product site, which sells ActaZ to law firms. It is separate from the per-firm tenant site above: `Marketing/*` pages, `MarketingLayout` and `components/marketing/` never import `Site/*`, `SiteLayout` or `components/site/*`, and tenant sites are unchanged.

### Structure

The approved canvas "Floresta & Lima" (https://claude.ai/artifact/Erpf6HQqMaf2ZdzVpFUa9J) is the source of truth. It replaces the earlier M8 glass design. Styles live in `resources/css/marketing.css` (`--mk-*` tokens scoped to `[data-marketing='root']`); `resources/css/app.css` is untouched. Geist comes from `data-ui-app`. Photos are Unsplash originals, recorded in `THIRD_PARTY_NOTICES` and served as AVIF at two widths (800 and 1600px) with the WebP as fallback; `scripts/build-marketing-photos.sh` rebuilds them. The page background is the off-white `--mk-page`, cards use `--mk-card` and form fields `--mk-field`, so nothing is white on white. The product screens are described below. The site has no login link: each firm signs in on its own address.

| Route | Inertia page | Notes |
| --- | --- | --- |
| `/` | `Marketing/Home` | Photo hero with the ERP's start screen, four-tab showcase, security band, FAQ (also `FAQPage` JSON-LD), demo CTA |
| `/produtos` | `Marketing/Produtos` | Seven module sections with one ERP screen each (the portal adds its phone view), connectors with the API screen; anchors `#agentes`, `#cofre`, `#peticionamento`, `#juridico`, `#crm`, `#financeiro`, `#portal`, `#integracoes` |
| `/solucoes` | `Marketing/Solucoes` | Size plans ("Preço sob consulta", no prices), practice-area tabs, team roles |
| `/clientes` | `Marketing/Clientes` | Marketing host only; the tenant host keeps its own `Site/Clients` page |
| `/seguranca` | `Marketing/Seguranca` | Isolation, sealed cases, deadlines, LGPD boundary, audit |
| `/blog` | `Marketing/Blog` | Featured article, article cards, text search and topic filter |
| `/blog/{slug}` | `Marketing/BlogPost` | One article: section index, law quotes, related articles, `BlogPosting` JSON-LD |
| `/recursos` | redirect | 301 to `/blog` |
| `/empresa` | `Marketing/Empresa` | About, careers and press cards, demo band |
| `/contato` | `Marketing/Contato` | Demo form with LGPD consent, posts to `/contato-comercial` |
| `/planos` | none | Permanent (301) redirect to `/solucoes`; removed from the sitemap; `og-planos.jpg` deleted |

### Product screens (#431)

Every product figure is a real capture of the ERP and the client portal, signed in as the fictional firm "Escritório Modelo". All data in them is invented, and each one is captioned "Dados fictícios". They replace the hand-drawn mocks, which had drifted from the product: they showed screens, figures and features that do not exist. A module with no screen gets no invented one.

- **Data and component:** `components/marketing/screens.ts` holds each screen's file name, pixel size, caption and pt-BR `alt`; `ProductScreen` frames it (`<picture>`, AVIF at half and full width, WebP fallback, intrinsic size, lazy except the hero). A screen is content, so it is never `aria-hidden`, and it is never wider than half its pixels, so it stays sharp at 2x.
- **Crops, not shrunk windows:** a whole 1440px window cannot be read in a 600px column, so each file is a crop of the part that matters, aligned to the interface's own cards. Phones (below 640px) get a narrower crop of the same subject where one exists. The layout stays the desktop one, except for the client portal and the clause library, which are captured on a phone. The hero shows the whole window. The assistant's section on `/produtos` shows the plan and then, from 640px up, the answer.
- **Rebuilding:** `scripts/build-marketing-screens.sh <source-dir>` crops and encodes every file from the 2x JPEG captures, which are not in the repository. The script's table names each capture, its expected size and its crop box; it stops when a capture has another size. After new captures, run it and look at every output before committing: a changed layout moves the crop boxes. When a box changes size, update `screens.ts` (`tests/marketing-site.test.mjs` compares the two).
- **Capturing:** use invented data only, with the assistant panel closed unless it is the subject, and check that no card shows an error, a raw tag or an internal document name.

- **Navigation:** disclosure mega-menu (not ARIA menu roles). Esc closes and returns focus; outside pointer and focus-out close it; it closes on navigation. Below `lg` a native `<dialog>` drawer with `<details>` groups. Every menu and footer link is a real route or an existing anchor.
- **Motion and SSR:** no `window`/`document` during render; animation respects `prefers-reduced-motion`.
- **Deviations from the canvas (conservative choices):**
  - Removed the placeholders: Clientes "[Condições comerciais...]" and the dashed reserved box, Empresa "[Texto sobre a equipe...]" and "[E-MAIL DE IMPRENSA]".
  - The blog (#389) replaced the Recursos page and its "Em breve" teasers. Articles are data files in `resources/js/components/marketing/blog/posts/` (one per article, typed blocks rendered by `PostBody`); to publish one, add the file, list it in `blog/index.ts` and add its slug, title and description to `src/http/handlers/marketing/blog.rs`. `tests/marketing-site.test.mjs` fails if the two lists differ. The sitemap, `llms.txt` and the Cloudflare export pick new articles up from that list. Legal citations in articles need a lawyer's review before publication.
  - Empresa "Ver vagas" and "Baixar o kit de imprensa" became "Fale com a equipe" (`/contato`). All demo CTAs go to `/contato`; "Entrar" uses `loginUrl`.
  - Tabs render only the selected panel. Below `lg` the hero scrim is uniform.
  - Hero images use WebP via CSS `image-set`; `hero-themis-1440.jpg` was removed. Hero and band classes carry a solid dark `background-color` fallback so contrast is computed against the scrim.
- **Copy rules:** claims describe shipped behaviour. No certifications, customer logos, testimonials, prices or promised legal outcomes. The footer states that ActaZ does not provide legal services.
- **SEO:** `MarketingHead` renders the title, description, canonical, `hreflang` `pt-BR` and `x-default`, the full Open Graph and X `summary_large_image` tags, and one JSON-LD `@graph` (`Organization`, `SoftwareApplication`, `BreadcrumbList`, plus `FAQPage` on Home). The builders live in `components/marketing/seo.ts`, are pure and run unchanged under SSR. The structured data deliberately omits `offers`, `aggregateRating`, `review`, `logo` and `sameAs`, because none of those exist yet. Inertia's SSR head serializer writes `undefined` props literally, so `MarketingHead` passes only defined attributes, and the test stub enforces this. JSON-LD escapes `<` so its `<script>` cannot be closed early.

### Search readiness (#380 follow-up)

- **Icons:** `favicon.svg` (the ActaZ balance mark), a regenerated multi-size `favicon.ico` (16/32/48, the old one was the pre-#379 logo), `apple-touch-icon.png` (180, opaque `#12322C`), `icon-192.png`, `icon-512.png` and `site.webmanifest` (`ActaZ`, `pt-BR`, theme `#12322C`) live in `public/`. `MarketingHead` emits the icon, touch-icon and manifest links via `iconTags()` in `seo.ts`, only with defined attributes. Tenant `Site/*` pages keep `/site-assets/favicon`; the only visible change is the default `/favicon.ico` fallback.
- **www:** global middleware `redirect_marketing_www` answers `www.<ACTAZ_MARKETING_HOST>` with a 301 to `ACTAZ_MARKETING_ORIGIN`, keeping path and query.
- **llms.txt:** `GET /llms.txt` on the marketing host only (404 elsewhere), `text/plain; charset=utf-8`, one line per page with absolute URLs; it carries `x-robots-tag: noindex, nofollow` exactly when indexing is off.
- **Share images:** `og-produtos`, `og-solucoes`, `og-clientes`, `og-blog` and `og-empresa` (1200x630, progressive JPEG, under 300 KB) use each page hero photo, a Floresta scrim, the ActaZ mark and wordmark, and Geist. `og-home` (hero Têmis photo), `og-seguranca` (courthouse) and `og-contato` (meeting) were regenerated in the same style, so all eight cards match.
- **Search Console:** optional `ACTAZ_GOOGLE_SITE_VERIFICATION` (Site config) adds `<meta name="google-site-verification">` through `seo.googleSiteVerification`. See `docs/deploy.md` for the production environment and the recommended DNS TXT Domain property.
- **Not done:** `<lastmod>` in the sitemap (no truthful date to derive) and a meta keywords tag (ignored by Google).

### Props contract (Rust handlers)

Defined in `resources/js/components/marketing/types.ts` (`MarketingPageProps`). Marketing pages must stay server-rendered: do **not** call `.without_ssr()` on them.

```ts
{
  seo: {
    title: string;            // without " | ActaZ"
    description: string;
    canonicalUrl: string;     // absolute https
    ogImageUrl: string;       // absolute https, or a path resolved against origin
    ogImageAlt: string;
    pageType: 'home' | 'produtos' | 'solucoes' | 'clientes' | 'seguranca' | 'blog' | 'artigo' | 'empresa' | 'contato';
    breadcrumbs: { name: string; url: string }[]; // Início first, current page last
  };
  origin: string;             // e.g. "https://actaz.com.br", no trailing slash
  loginUrl: string;           // ERP login
  contactFlash?: { status: 'sent'; message: string } | null;
}
```

`POST /contato-comercial` (Inertia `useForm`) sends `name`*, `email`*, `firm`, `phone`, `team_size` (`1` · `2-5` · `6-20` · `21+`), `message`*, `lgpd_consent`* (`true`), `consent_text_version` (`marketing-demo-2026-12`) and the `website` honeypot, which must be empty. Fields marked * are required. Validation errors come back through the standard Inertia `errors` keys, using the same field names. Success redirects back with `contactFlash`.

### Images (`public/images/marketing/`)

Served unhashed from `public/`, so Open Graph URLs stay stable. Source: two editorial artworks generated for ActaZ with Nano Banana (Google Gemini image generation). The copyright is ActaZ-owned, there is no third-party licence and no real person is depicted: a Themis/Justitia marble statue on a portico at dusk, and a classical travertine arcade on navy with liquid-glass accents. Both originals are 1344×756 JPEG. `scripts/build-marketing-images.py <source-dir> <repo>` regenerates every file below with Pillow. The two originals are not committed yet; they should move to durable storage (#177) so the script can be re-run by anyone. The OG typography uses Instrument Serif and Instrument Sans (SIL OFL 1.1, from `@fontsource`).

| File | Source | Size (px) | Bytes | Use |
| --- | --- | --- | --- | --- |
| `hero-themis-800.webp` | Themis | 800×450 | 20,790 | Hero `srcset` (mobile) |
| `hero-themis-1440.webp` | Themis | 1440×810 | 48,722 | Hero `srcset` (desktop). LANCZOS upscale of about 7% from 1344px |
| `hero-themis-1440.jpg` | Themis | 1440×810 | 105,481 | Hero fallback `src`, progressive JPEG |
| `og-home.jpg` | Themis + pt-BR overlay | 1200×630 | 101,363 | Open Graph and X for `/` |
| `og-seguranca.jpg` | Arcade + pt-BR overlay | 1200×630 | 95,505 | `/seguranca` |
| `og-contato.jpg` | Themis + pt-BR overlay | 1200×630 | 96,928 | `/contato` |

The hero `<img>` has `fetchpriority="high"` and intrinsic `width`/`height` (1440×810) for LCP and CLS. `tests/marketing-site.test.mjs` fails if an OG image is not exactly 1200×630 or reaches 300 KB (307,200 bytes). WhatsApp drops larger previews.

### Social-sharing verification checklist

Run these checks on the deployed marketing host for `/`, `/produtos`, `/solucoes`, `/clientes`, `/seguranca`, `/blog`, `/empresa` and `/contato` (new pages reuse `og-home.jpg`). Previews are cached, so re-scrape after every image or copy change.

1. **Facebook Sharing Debugger** (`https://developers.facebook.com/tools/debug/`): paste the URL and click **Debug**, then **Scrape Again**. Expect no warnings for `og:image`, the image at 1200×630, and the pt-BR title and description. Fix any "inferred property" warning.
2. **LinkedIn Post Inspector** (`https://www.linkedin.com/post-inspector/`): inspect the URL. Expect the large image, the title and the description. LinkedIn caches for about 7 days, and inspecting refreshes the cache.
3. **X card preview:** X no longer offers the standalone Card Validator. Paste the URL into a new post on x.com (do not publish it) and check the `summary_large_image` card, its image and its title. If the card is missing, check `twitter:card` and the image's absolute https URL.
4. **WhatsApp:** send each URL in a real chat, for example to yourself, from WhatsApp mobile. Expect the thumbnail, the title and the description. WhatsApp needs an absolute https image under 300 KB and caches per URL, so append `?v=2` to retest after a change.
5. Validate the structured data with the Schema.org validator (`https://validator.schema.org/`) and Google's Rich Results Test (`https://search.google.com/test/rich-results`). `FAQPage` should parse on `/`, and `BreadcrumbList` on every page. The Rich Results Test will report `SoftwareApplication` as not eligible, because Google requires `offers` or a rating for that result type. This is intentional: do not invent a price or rating to silence it. If the Rich Results Test no longer lists `FAQPage`, use the Schema.org validator for it.
6. Record the date, URL, checker and result for each page in the PR before marking #210's acceptance criteria done.
