# ActaZ Design System (M8 · #207)

This is the foundation for the new ERP UI: design tokens, dark mode, the liquid-glass material, and the shared accessible primitives. Waves 2 (#208) and 3 (#209) build screens on it. To see the visual language in light and dark mode, open [`mockups/index.html`](mockups/index.html) in a browser. It is self-contained.

The public website (`Site/*`) **does not use this system**. It keeps its Figma tokens (`navy`, `sand`, `gold`, `ink`, …) in the first `@theme` block of `resources/css/app.css`. Everything here was added after that block, with new names only. Site pages never get `data-theme` or `data-ui-app`.

## 1. Files

| Path | What it is |
| --- | --- |
| `resources/css/app.css` | Raw tokens (`--ax-*` on `:root` and `:root[data-theme='dark']`), Tailwind mapping (`@theme inline`), glass material, a11y media fallbacks |
| `resources/views/app.html` | No-FOUC inline script, for pages outside `Site/` and `Marketing/` only |
| `resources/js/lib/theme.ts` | Theme preference logic (pure, SSR-safe) |
| `resources/js/lib/liquid-glass/` | Capability resolver, WebGL2 budget, shared WebGL2 manager, shaders, React hooks |
| `resources/js/components/ui/` | Primitives, exported from `index.ts` |
| `tests/ui-*.test.mjs` | Contrast, theme, glass and primitive a11y tests (`npm run test:js`) |
| `THIRD_PARTY_NOTICES` | MIT notice for the adapted liquid-glass code |

## 2. Tokens

Raw values live in `--ax-*` custom properties (hex, so the contrast test can parse them). Tailwind utilities are mapped from them, so `bg-surface` or `text-foreground-muted` switch with the theme at runtime.

### Color (utility name → role)

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| `background` | `#f6f4ee` | `#0d131e` | Page (warm paper / deep navy) |
| `surface` | `#ffffff` | `#141b29` | Cards, tables, forms |
| `surface-elevated` | `#ffffff` | `#1a2334` | Menus, solid glass fallback |
| `surface-subtle` | `#eeebe3` | `#101724` | Table headers, footers, kanban columns |
| `foreground` | `#18202e` | `#ece7dc` | Body text |
| `foreground-muted` | `#4d5566` | `#a6adbb` | Secondary text (still ≥ 4.5:1) |
| `border` | `#dcd6c8` | `#283246` | Decorative dividers only |
| `border-strong` | `#7d7666` | `#7a859a` | Control borders (≥ 3:1) |
| `ring` | `#2a62a8` | `#8fb8f2` | Focus outline (≥ 3:1) |
| `primary` / `-foreground` | navy `#1e2e45` / white | slate `#cdd8ea` / navy | Main actions, active option |
| `accent` / `-foreground` | antique gold `#6f5f24` / white | `#d9c78f` / ink | Brand accent, avatar, highlights |
| `success`, `warning`, `danger`, `info` (+ `-foreground`) | | | Status text and filled controls |
| `{neutral,info,success,warning,danger,gold}-subtle` / `-emphasis` | | | Badge background / text |

Every text pair is ≥ 4.5:1, and every UI pair is ≥ 3:1, in both themes on `background` and all three surfaces. `tests/ui-tokens-contrast.test.mjs` enforces this. When you change a value, run `npm run test:js`.

### Type

- **Display and headings:** `font-serif` (Instrument Serif). Page titles, card titles, dialog titles, KPI numbers.
- **UI and body:** `font-sans` (Instrument Sans). Everything else.
- Tabular numbers (CNJ numbers, money, dates): `tabular-nums`. Show dates as `dd/MM/yyyy` and money as `R$ 1.234,56`, using `resources/js/i18n`.

### Shape, depth, spacing, motion

| Kind | Tokens |
| --- | --- |
| Radius | `rounded-control` (0.5rem: inputs, buttons), `rounded-card` (0.75rem), `rounded-panel` (1rem: dialogs, sidebar), `rounded-pill` |
| Elevation | `shadow-elev-1` (cards), `shadow-elev-2` (glass chrome, popovers), `shadow-elev-3` (dialogs) |
| Spacing | Tailwind's scale, plus `gap-stack` (1rem), `p-gutter` (1.5rem), `py-section` (2.5rem) |
| Easing | `ease-standard`, `ease-emphasized`, `ease-exit` |
| Durations | `--ax-duration-fast` 120ms, `--ax-duration-base` 200ms, `--ax-duration-slow` 320ms |
| Glass | `--ax-glass-frosted` / `--ax-glass-clear` (tint), `--ax-glass-solid` (fallback), blur 18px / 8px, saturate 1.6 |

Under `prefers-reduced-motion: reduce`, every transition and animation inside `[data-ui-app]` (plus `.ax-glass` and `.ax-motion`) is instant.

## 3. Dark mode

- The preference is `light` | `dark` | `system`, stored in `localStorage['actaz:theme']`. `system` stores nothing and follows `prefers-color-scheme` live.
- The resolved theme goes on `<html data-theme="light|dark">`, and the preference on `data-theme-preference`. Tailwind's `dark:` variant follows `data-theme`.
- **No FOUC:** `app.html` runs a tiny inline script before CSS and JS load, but only when `page.component` starts with neither `Site/` nor `Marketing/`. The ActaZ marketing site (#210) uses the light tokens only, with no theme toggle, so it never gets `data-theme` and never flashes dark. No CSP header is set today. If one is added, the script needs a nonce or hash.
- `color-scheme` and the page background switch only when the new shell is mounted (`:root:has([data-ui-app])`). Pages that are not yet migrated, and Site pages, keep their look, with no dark flash before mount.
- Before React mounts, a client-rendered page shows the browser's default background. To paint the themed background from the first frame, #208 should opt migrated pages in on the server: for example, add `data-ui-app` to `<body>` in `app.html` for those page components, or extend the `{% if %}` there. Keep `Site/` excluded.

### Wiring the shell (#208)

```tsx
import { CommandMenu, ThemeProvider, ToastProvider } from '@/components/ui';

<div data-ui-app className="min-h-screen">
    <ThemeProvider>
        <ToastProvider>
            {/* sidebar, topbar (ThemeToggle, CommandMenu), page */}
        </ToastProvider>
    </ThemeProvider>
</div>
```

`ThemeProvider` removes `data-theme` on unmount, so client-side navigation back to the public site is clean. Use `useTheme()` to read `{ preference, resolvedTheme, setPreference }`.

## 4. Glass or solid

Glass is reserved for **chrome**: the frame around content, never the content itself.

| Glass (`GlassSurface`, `Card surface="glass"`, `Tabs variant="glass"`, `Button variant="glass"`) | Always solid |
| --- | --- |
| Sidebar, topbar, command search, tab bar, dialogs (chrome), toasts, popovers, KPI/hero cards | Tables, dense forms, legal text (petitions, publications, contracts), calculators, document viewers, scrolling lists, kanban cards, anything users read for long |

Levels:

- `frosted` (default): the most legible. Both `foreground` and `foreground-muted` text are allowed on it.
- `clear`: more see-through. Use only `foreground` text and large or decorative content on it.
- `none`: a solid surface with the same shape. Use it to opt out locally.

Dialogs use glass for the chrome (header, edge) and a solid `bg-surface` body. A table has no glass option at all.

## 5. Liquid-glass engine and fallbacks

`resolveGlassMode(level, environment)` is pure and tested. It returns one of these modes:

| Mode | When | Rendering |
| --- | --- | --- |
| `solid-contrast` | `forced-colors: active` or `prefers-contrast: more` | Opaque `surface`, strong border, no blur. Uses `Canvas`/`CanvasText` in forced colors |
| `solid` | Level `none`, `prefers-reduced-transparency: reduce`, or no `backdrop-filter` support | Opaque `--ax-glass-solid` |
| `css` | No WebGL2, WebGL turned off (`glassSettings.webglDisabled`), the WebGL budget spent, context lost, or dialogs | CSS `backdrop-filter` blur and tint |
| `webgl` | Everything is available | CSS blur plus the WebGL2 lighting layer (rim, top reflection, specular, edge shade) |

- **Reduced motion:** the lighting layer never animates. It paints once per resize or theme change. Without reduced motion, it follows the pointer (one frame per `pointermove`). There is no continuous loop.
- **One WebGL2 context for the whole app:** `getGlassManager()` is a lazy singleton that owns one canvas and one context. It renders each surface and copies the result into that surface's own 2D canvas. At most `MAX_WEBGL_SURFACES` (6) surfaces hold a slot at once, and the rest get CSS glass. Fixed chrome mounts first and keeps its slots. Dialogs and the command menu never take a slot. If the context is lost, every surface drops to CSS.
- The same fallbacks also exist as CSS media queries, so they apply before hydration and when JS fails. Server and first client renders assume `css` mode.
- The engine is adapted (MIT) from `bilalgursen/liquid-glass` at `eb79ea775ff7f099145a2731c4468dc756337fbf`; see `THIRD_PARTY_NOTICES`. **No refraction yet.** Unlike upstream, it never snapshots or samples the page, so nothing behind the glass is bent. The backdrop blur is CSS, and WebGL only paints lighting over it (rim line, top reflection, specular, edge shade). No `@ui-sdk/*` package is used. If true edge refraction is wanted later, port upstream `controls/glass/refractionMap.ts` to bake a displacement map for an SVG `feDisplacementMap` inside `backdrop-filter`. Only Chromium supports that, so it must be feature-detected, keeping the current CSS blur everywhere else.
- The highlight constants (`TOP_GAIN`, `SPEC_GAIN`, `DARK_DIM` in `shaders.ts`) are part of the contrast test: text on lit glass must stay AA.

## 6. Primitives API

Import everything from `@/components/ui` (or a relative path). All copy is pt-BR. Every control has a visible `:focus-visible` ring (`ax-focus-ring`).

| Component | API | Accessibility |
| --- | --- | --- |
| `Button` | `variant` `primary`·`secondary`·`ghost`·`danger`·`glass`; `size` `sm`·`md`·`lg`; `loading`, `loadingLabel` ("Carregando"), `leadingIcon`. `buttonClasses()` styles `<Link>` | `type="button"` by default. While loading: `aria-busy`, clicks blocked, focus kept |
| `FormField` | `label`, `hint`, `error`, `required`, `id`; wraps one control. `useFormField()` for custom controls | `label[for]`, `aria-invalid`, `aria-describedby` = error then hint |
| `Input`, `Textarea` | Native props | Pick up the FormField wiring automatically |
| `Select` | `options` (`{ value, label, disabled? }[]`) or `<option>` children, `placeholder` ("Selecione…") | Native `<select>`, so platform keyboard and screen-reader support |
| `Dialog` | `open`, `onClose`, `title`, `description`, `footer`, `size` `sm`·`md`·`lg`, `closeOnBackdrop` (default true; set false for dirty forms), `closeLabel` ("Fechar") | Native `<dialog>.showModal()`: inert page, Escape. Adds initial focus (the element with `data-autofocus`, else the first focusable), focus restore, backdrop click, `aria-labelledby`/`aria-describedby` |
| `Tabs`, `TabList`, `Tab`, `TabPanel` | `value`/`defaultValue`/`onValueChange`, `variant` `line`·`glass`; `TabList label` | Roving `tabindex`; ←/→/Home/End move and select; `tablist`/`tab`/`tabpanel` ids linked |
| `Table`, `TableHead`, `TableBody`, `TableRow`, `TableHeaderCell`, `TableCell`, `TableEmpty` | `caption` (required), `captionHidden`, `stickyHeader`, `wrapperClassName` (e.g. `max-h-[60vh]`); `TableHeaderCell sort onSort`; `nextSortDirection()` | Always solid. The scroll wrapper is a focusable, labelled region. `scope="col"`, `aria-sort`, sort `<button>`. Empty-state copy "Nenhum registro encontrado." |
| `Card` (+ `CardHeader`, `CardTitle`, `CardDescription`, `CardContent`, `CardFooter`) | `surface` `solid` (default) · `glass` (KPI/hero only) | `CardTitle as` sets the heading level |
| `Badge` | `tone` `neutral`·`info`·`success`·`warning`·`danger`·`gold`, `dot` | AA in both themes. The text carries the meaning; the dot is decorative |
| `ToastProvider`, `useToast()` | `notify({ title, description?, tone?, duration? }) → id`, `dismiss(id)` | Always-mounted `role="status"` (polite) and `role="alert"` (danger) regions. Close button "Fechar notificação". Escape closes. Hover or focus pauses. `danger` toasts stay until dismissed. Default 6s |
| `Popover` | `trigger` (a button element), `label`, `align` `start`·`end`, `open`/`onOpenChange` | Trigger gets `aria-expanded`, `aria-controls`, `aria-haspopup`. Focus moves into the panel. Escape closes and returns focus. Outside click closes |
| `CommandMenu` | `groups: { id, label, items: { id, label, keywords?, hint?, onSelect }[] }[]`, `open`/`onOpenChange`, `shortcut` (⌘K/Ctrl+K, default on), `label`, `placeholder` | Modal combobox: `aria-activedescendant`, ↑/↓ wrap, Enter runs, Escape closes. Grouped `listbox`. Accent-insensitive search ("acao" → "Nova ação"). Result count in `role="status"` |
| `GlassSurface` | `level`, `as` (`div`·`aside`·`header`·`nav`·`section`·`footer`), `radius` (px, for the optics) | Exposes `data-glass` and `data-glass-mode`. Fallbacks as in §5 |
| `ThemeProvider`, `useTheme`, `ThemeToggle` | `ThemeToggle showLabels` | `role="group" aria-label="Tema"`, three `aria-pressed` buttons: Claro, Escuro, Sistema |

Helpers: `cn()`, `focusFirst()`, `focusableIn()`, `nextRovingIndex()`, `filterCommandGroups()`, `normalizeSearch()`.

### Rules for #208 and #209

1. Use tokens, not raw Tailwind palette colors (`slate-*`, `blue-*`), in new screens.
2. Apply glass only per §4. If you need glass for a new kind of surface, update this document first.
3. Keep every `.ts`/`.tsx` file ≤ 500 lines and every function ≤ 40 lines (`python3 scripts/stylus-guard.py`). Split big screens into components and hooks.
4. Add a case to `tests/ui-primitives.test.mjs` for every new interactive primitive. Use `tests/support/bundle.mjs` to load TSX.
5. Add every new color token to both theme blocks. The contrast test fails when a pair falls below AA.
