# ADR 0091: Every Firm Has Its Own Public Website, and a Switch for It

- **Status:** Accepted
- **Date:** 2026-12-24
- **Issue:** [#495](https://github.com/luisfelipeluis49/actaz/issues/495)
- **Related:** [ADR 0010](0010-website-assistant-gemini.md) (assistant), [ADR 0026](0026-public-site-identity-gate.md) (public identity), [ADR 0059](0059-multi-tenant-website-theming.md) (theme), [ADR 0090](0090-first-production-start.md) (`firm:create`)

## Context

The website was built for one firm, which is now the demo firm. Its texts, claims, people, photos, phone, address and
logo were in the code, and so was the knowledge of the assistant. Every other firm's domain showed them too.

A lawyer's advertising may only inform, and it names who is responsible and the OAB registration (CED arts. 39, 44 and
46, Provimento OAB 205/2021). Another firm's claims on the domain of a firm break that.

## Decision

### 1. One public view of a firm

`services::public_site::PublicSite` is what visitors may know about the firm of the host. The pages, the structured data,
the sitemap, the booking form and the assistant's instructions all read it. A value that the firm has not published is
absent. There is no default text and no fallback to another firm. A host without a firm gets 404.

The content is in `firms.public_site_content` (JSONB): phone, e-mail, address, office hours, practice areas and the
lawyers that the firm chose to show. It is a column and not a table, because it is read with the firm on every request
and nothing queries it. The list of lawyers is typed by an administrator and never taken from the members. Phone and
address of the firm's record only fill in the form the first time. They become public when an administrator saves it,
because the address of a small firm may be a home. The same holds for the sign-in pages of the client portal and for
both privacy notices: without a published contact, a notice points to the contact the person already has with the firm.

### 2. The demo firm is data

The seeder writes a `demo` part into the content of the demo firm, and that part alone selects the pages designed for it
(`Site/Home`, `Site/Office`, `Site/PracticeAreas`, `Site/PracticeArea`). The slug does not. The seeder runs only with
`APP_ENV=local` or `testing`. The settings page neither shows nor changes this part. All other firms get `Site/Firm/*`,
and both share the forms, the privacy notice and the frame.

### 3. Neutral pages

A page or a section without data does not exist: it has no entry in the menu or the sitemap, and its address answers
404. The booking page is not linked while the forms are closed (ADR 0026). The page of an area says what the field of law covers. The other wording is about the website itself. There are no
photos. The mark is the logo of the firm, or its initials in its colours; `/site-assets/icone.svg` is the same as an
icon.

### 4. The assistant says what it does not know

The instructions name the firm of the host and hold only its data and its FAQ. Each missing value is listed as
"não informado", with the rule to say so. Nothing is cached between firms, and the website assistant uses no embeddings.

### 5. The switch "Site público"

`firms.website_enabled` turns the website on or off, at `POST /adm/site-identity/{firm_id}/website-status`. It is a
request of its own, so saving texts never puts a website online. Off:

- `/` leads to the login page, which links to the client portal on every host of a firm;
- the content pages, their forms, the assistant and the sitemap answer 404, before any other check;
- `robots.txt` disallows everything;
- the privacy notice stays, without menu, forms and assistant, and shows no other data of the website;
- the login, the portal, the invitations and the webhooks go on.

The middleware `require_public_website` closes the group of routes, so a new page in the group is closed as well.

The column defaults to off in the database. `firm:create` creates a firm with the website off, because nobody has
checked its texts yet, and the command has no option for it. Firms that existed before keep their website. An
administrator can turn it on only after the public identity of ADR 0026 is complete, and while it is on, no save may make
a complete identity incomplete. A firm that was on and incomplete before may fill it in step by step. While it is off, the ERP does not ask for that
identity on every page.

### 6. Two administrators at once

The content and the identity each carry a `revision`. A form sends the one it was loaded with, and the save compares it
under the lock of the firm. Otherwise an old tab would publish an address or a lawyer again that somebody has removed. After
a refusal the form keeps the old revision together with what was typed, so a second click is refused as well.

## Consequences

- A new firm shows nothing to the public by accident.
- A firm chooses its areas from the list of `support::practice_areas`, the same as for its cases. Each area has a
  definition written by ActaZ, so no firm types a text about itself there. The website shows the areas by title. The demo
  firm keeps the order of its design until somebody changes its choice of areas (#498).
- There is no editor for free text. ADR 0026 ties one to a warning about the ethics rules.
- Rust does not draw the pages. `tests/own_website` walks through every public address of the router and keeps the props
  of the pages in a file; `tests/own-website.test.mjs` draws them and searches the result.
