# ActaZ Design System

The foundation of the ERP interface: tokens, dark mode, the liquid-glass material, movement, and the shared accessible controls. The look was approved on 2026-12-20 (Floresta & Lima: deep green, lime, warm off-white).

The public website uses its own tokens (first `@theme` block of `resources/css/app.css`, see [website.md](website.md)). Its pages never get `data-theme` or `data-ui-app`.

## 1. Files

| Path | What it is |
| --- | --- |
| `resources/css/app.css` | Raw tokens (`--ax-*` on `:root` and `:root[data-theme='dark']`), Tailwind mapping (`@theme inline`), glass material, movement rules, media fallbacks |
| `resources/views/app.html` | Inline script that sets the theme before the first paint |
| `resources/js/lib/theme.ts` | Theme preference logic (pure, SSR-safe) |
| `resources/js/components/liquid-glass/` | Vendored Liquid Glass UI kit: the shell's own controls. The only WebGL engine; do not edit |
| `resources/js/components/motion/` | Movement (§7). Import from its `index.ts` |
| `resources/js/components/ui/` | Shared controls (§6). Import from its `index.ts` |
| `resources/js/layouts/erp/` | The shell: sidebar, top bar, page header, drawer |
| `tests/ui-*.test.mjs` | Contrast, theme, glass, movement and accessibility tests (`npm run test:js`) |

## 2. Tokens

Raw values live in `--ax-*` custom properties (hex, so the contrast test can parse them). Tailwind utilities are mapped from them, so `bg-surface` or `text-foreground-muted` follow the theme at runtime. Never use raw palette colours (`slate-*`, `#fff`) in a screen.

### Color (utility name → role)

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| `background` | `#e9ede3` | `#12322c` | Page |
| `surface` | `#fbfcf9` | `#183d36` | Cards, tables, forms |
| `surface-elevated` | `#ffffff` | `#1d463e` | Menus, dialogs |
| `surface-subtle` | `#f1f4ec` | `#15372f` | Table headers, footers, quiet areas |
| `input` | `#f1f4ec` | `#143530` | Fields. Darker than the card they sit on, so no white on white |
| `foreground` / `foreground-muted` | `#10231d` / `#4f5f58` | `#f1eee0` / `#b4c8bf` | Text (both ≥ 4.5:1) |
| `border` / `border-strong` | `#d9e1d3` / `#7a8b82` | `#2f564d` / `#7c978d` | Dividers / control borders (≥ 3:1) |
| `primary` / `-foreground` | forest `#0f3d33` / white | lime `#c6f05c` / ink | The main action |
| `accent` | `#1f7a4f` | `#8ee6a8` | Marks and small highlights |
| `highlight` / `-foreground` | lime `#c6f05c` / ink | same | Brand spots: avatar, assistant |
| `success`, `warning`, `danger`, `info` (+ `-subtle`, `-emphasis`) | | | Status. `-emphasis` is text on `-subtle` |

Lime never carries white text. Gradients belong to the brand (logo, main button, assistant card), not to content. `tests/ui-tokens-contrast.test.mjs` checks every pair in both themes.

### Type

- **Everything:** Geist (`font-sans`; `font-serif` maps to it too). Titles are 600 and tight. Page title 36 px, section title 17 px, text 14 px, notes 12 to 13 px.
- **Case numbers, shortcuts and codes:** Geist Mono (`font-mono`).
- Numbers that line up or change: `tabular-nums`. Dates `dd/MM/yyyy`, money `R$ 1.234,56`, through `resources/js/i18n`.
- Labels are sentence case. No uppercase labels above titles.

### Shape, depth, spacing

| Kind | Tokens |
| --- | --- |
| Radius | `rounded-control` (10 px: fields), `rounded-card` (16 px), `rounded-panel` (20 px: dialogs), `rounded-pill` (every button) |
| Elevation | `shadow-elev-1` (cards), `shadow-elev-2` (popovers), `shadow-elev-3` (dialogs) |
| Sizes | Controls 40 px (`sm` 32 px), table rows 48 px, 8 px between buttons, 16 px between tiles, 24 px between sections (`space-y-6`) |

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

Liquid glass is the material of **controls and of the frame around the page**, never of what people read.

| Glass | Solid |
| --- | --- |
| Top-bar buttons, search bar, menus and the drawer (WebGL kit); page buttons, filter pills, segmented controls (`.ax-pill-*`, plain CSS); dialogs' chrome, popovers, toasts, the assistant panel (`GlassSurface`, CSS) | Cards, tables, forms, legal text, documents, lists, kanban |

- The WebGL kit is for the shell only: a page can hold any number of `.ax-pill-*` buttons, but each refracting host costs a canvas. Never put `components/liquid-glass` inside a moving card.
- `GlassSurface` renders `data-glass` (`frosted`, `clear`, `none`) and `data-glass-mode`. With `prefers-reduced-transparency`, `prefers-contrast: more` or `forced-colors` it turns solid through CSS alone, before hydration.
- Muted text is allowed on `frosted`; on `clear` use full `foreground` only.
- Keyboard shortcuts show the key of the system: `useCommandShortcut()` returns `⌘K` or `Ctrl K`.

## 5. Anatomy of a screen

```tsx
<ErpLayout firmName={firm.name} title="Processos" description="128 ativos, 9 parados há mais de 60 dias" actions={<…/>}>
    <Head title="Processos" />
    <div className="space-y-6">
        <FilterBar …/>
        <Table …/>
    </div>
</ErpLayout>
```

- `ErpLayout` prints the only `h1` and the page gutter. `lead` is one quiet line above the title (the day, on Início). No page adds a title, a `<main>` or a `max-w-*` container of its own.
- `actions` holds at most one primary button, on the right of the secondary ones. Everything else goes in the screen or in a menu.
- Sections have an `h2` through `Section`. A table is already a card: use `Section variant="plain"` around it.
- An empty list shows `EmptyState` with the next step, never a table with only a header.
- Links to sibling screens belong in the sidebar, not in a row of buttons.
- A link never loads its page ahead (`prefetch`): requesting some pages is recorded as a view of a sealed case (#402).
- One line of help is enough. Explain rules where the choice is made (field hint), not in a paragraph above the form.

## 6. Shared controls

Import from `components/ui`. Copy is pt-BR. Every control has a visible focus ring (`ax-focus-ring`).

| Component | API | Notes |
| --- | --- | --- |
| `Button`, `buttonClasses()` | `variant` `primary`·`secondary`·`ghost`·`danger`; `size` `sm`·`md`·`lg`; `loading`, `leadingIcon` | One primary per view. While `loading` it keeps focus and blocks clicks. A changing label swaps by itself |
| `Section`, `SectionLink` | `title`, `description`, `actions`, `variant` `card`·`plain`, `as`; `href` | Named by its heading. The link is the quiet "Ver todos" of its title row |
| `Stat` | `label`, `value`, `hint`, `tone`, `href`, children (small chart), `details` | Solid. The whole tile is the link. `details` says in words what the chart shows, for assistive technology |
| `Notice` | `tone`, `title`, `titleAs`, `action`, `role` | `role="status"` for results, `"alert"` for errors. `titleAs="h2"` when it is a part of the page |
| `EmptyState` | `title`, `icon`, `action`, children | |
| `useFilters`, `FilterBar`, `FilterGroup`, `FilterSearch`, `FilterSelect`, `FilterDate`, `FilterToggle` | `useFilters(url, filters, { defaults, fixed })`; `FilterBar label filters summary end` | Filters live in the address and apply as they change: there is no "Filtrar" button. `summary` is the announced result count |
| `Segmented`, `SegmentedLinks` | `label`, `options`/`items`, `value`/`current` | Two to five choices, all in sight. Links when each choice has its own address |
| `Tabs`, `TabList`, `Tab`, `TabPanel` | `value`/`defaultValue`/`onValueChange`, `variant` `line`·`glass` | Arrow keys, Home and End |
| `FormField` + `Input`, `Textarea`, `Select` | `label`, `hint`, `error`, `required` | Wires label, `aria-invalid` and `aria-describedby`. The error opens its own room |
| `Dialog` | `open`, `onClose`, `title`, `description`, `footer`, `size`, `closeOnBackdrop` | Native `<dialog>`. Set `closeOnBackdrop={false}` when typed text could be lost |
| `useConfirm()` | `if (await confirm({ title, description, confirmLabel, tone }))` | Instead of `window.confirm`. Name the action on the button ("Excluir modelo"), not "OK" |
| `Menu` | `label`, `items` `{ label, href, onSelect, tone, separated, … }`, `trigger` | The actions of one thing: a "…" at the end of a row, or "Mais" beside the main action. A dialog opened from it grows out of the item and folds back into the button |
| `Popover`, `CommandMenu` | `trigger`, `label`, `align`, `floating` (over dialogs and scrolling boxes, inside the window); `groups` | Escape closes and returns focus |
| `useToast()` | `notify({ title, description, tone })` | Results of actions whose place on screen is gone |
| `Table`, `TableHead`, `TableBody`, `TableRow`, `TableHeaderCell`, `TableCell`, `TableEmpty` | `caption` (required), `captionHidden`; `sort`, `onSort` | Scrolls inside itself. Rows need stable keys, so they can move |
| `Badge` | `tone`, `dot` | The words carry the meaning |
| `Facts` | `items` `{ label, value, wide }`, `columns` | What is known about a record. Unknown facts go in one quiet line, not in a column of dashes |
| `Avatar`, `DateBlock` | `name`, `named`; `date`, `tone` | A person as initials; a day at the start of a row about a date |
| `Card` | `as` | For anything that is not a titled `Section` |

## 7. Movement

**Nothing appears, disappears or jumps.** A button becomes the form it opens; a form becomes the row it saved; what goes away returns to where it came from. Everything runs on one set of springs (`components/motion/tempo.ts`), so the whole screen behaves like one material.

How it works: React's tree is always in its final state. What enters is animated in place from the control that opened it; what leaves is an inert, unnamed copy that folds back. Focus, forms, tests and assistive technology never wait for an animation, and with `prefers-reduced-motion` the result is there at once.

### One mechanism per kind of change

| What changes | Use |
| --- | --- |
| A button opens a form or panel in the page | `Unfold` (the button turns into the panel and back) |
| A button opens a dialog, popover or menu | `Dialog`, `Popover`, `CommandMenu`: they grow out of the pressed control by themselves |
| Part of the page comes and goes without its own button | `{open && <Reveal>…</Reveal>}` |
| Rows or cards join, leave or change places | `TableBody` does it; for other lists `<Lively as="ul">`. Stable keys |
| A word, icon or count turns into another | `<Swap value={…}>`; `Button` labels do it by themselves |
| The mark of the current choice | `Segmented`, `Tabs`, or `<Thumb trail>`; `sharedTrail(name)` when each choice is a page |
| A small thing laid over another (counter, dot, chip) | `Pop` |
| Content takes another's place | Nothing to do inside a page: the old part fades out over the new one, which grows from its size. For a surface: `arrive(element)` |
| A box follows the height of what it holds | `SmoothHeight` |
| A surface you position yourself | `useSurface(ref, pane => ({ from }))` |
| `<details>`, `<select>`, checkboxes | CSS already moves them |
| Another page | Nothing to do: the old screen dissolves, the new one builds itself, and the pressed name travels into the title |
| The same page with new data | Nothing to do (`soften.ts`): words fade into the new ones, a part that joins opens its room, one that leaves folds away, sections slide, and a table closes or opens with its rows and slides its columns |
| Parts shown in turn (panels, steps) | Give them `hidden`, or render one or the other: the old one turns into the new one |

### Rules

1. Never add a transition library, `setTimeout` for an animation, or an `isClosing` state. If a case is missing, extend the kit.
2. Movement answers a person's action or shows that something changed. No looping decoration, no entrance on scroll. The only thing that repeats is the sign that work is running.
3. Keep 100 to 500 ms. Things that go are quicker than things that come.
4. Never blank an area to fill it again: what leaves stays in sight, as an inert copy, until what takes its place is there.
5. Animate `transform`, `opacity` and, for one element at a time, its size. Never `box-shadow`, `filter: blur` over large areas, or the size of long tables.
6. Do not transform an ancestor of a WebGL glass button.
7. A live clock or counter gets `aria-live="off"`; the floor ignores texts that change more than once every 1.5 s.
8. Check with reduced motion on: same content, same focus, no movement.

## 8. Before you finish a screen

1. `npm run check`, `npm run test:js`, `python3 scripts/stylus-guard.py` (files ≤ 500 lines, functions ≤ 40 lines, nesting ≤ 3).
2. axe WCAG 2.1 AA in light and dark, no horizontal overflow at 1280, 1440 and 1920 px.
3. Open and close everything that opens, by mouse and by keyboard; Escape returns focus to the control.
4. A new control needs a case in `tests/ui-primitives.test.mjs` or `tests/ui-lists.test.mjs`; a new colour token goes in both theme blocks.
