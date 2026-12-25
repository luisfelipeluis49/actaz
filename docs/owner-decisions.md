# Owner Decisions

Dated log of product decisions made by the owner that the ADRs don't fully capture. Rules live in [AGENTS.md](../AGENTS.md); the plan lives in [roadmap #77](https://github.com/luisfelipeluis49/actaz/issues/77) and [docs/roadmap.md](roadmap.md).

## Legal questions
- Gemini's answers in [#81](https://github.com/luisfelipeluis49/actaz/issues/81) are the decisions and are implemented as given. A lawyer reviews only the finished product, so no work waits on counsel. `TODO(legal)` is a pointer for that final review, never a blocker.

## 2026-12-05 — M4 Agents & Vault
- LLM provider: Gemini API through an API key (ADR [0046](adr/0046-llm-provider-and-crates.md)).
- Vault storage: S3-compatible abstraction, Laravel Cloud object storage first, AWS S3 otherwise, local disk in dev (ADR [0047](adr/0047-vault.md)).

## 2026-12-06 — M5 Channels
- WhatsApp: manual per-firm WABA under one ActaZ Meta app, dedicated number, neutral Utility-only collection reminders (ADR [0057](adr/0057-whatsapp-cloud-api-onboarding.md)).
- Signing: cloud A3 only if free at the start, otherwise a hosted platform first (ADR [0056](adr/0056-icp-brasil-a3-cloud-signing.md), [0068](adr/0068-electronic-signatures.md)).
- Client portal: e-mail magic link plus code, curated opt-in per case (ADR [0058](adr/0058-client-portal.md)).
- Website theming: presets only, no custom CSS (ADR [0059](adr/0059-multi-tenant-website-theming.md)).

## 2026-12-10 — M6 checkpoint
- Sealed cases may be monitored through Judit with a per-case admin opt-in ([#204](https://github.com/luisfelipeluis49/actaz/issues/204)). Currently disabled.
- Confidential cases and documents stay out of the LGPD data-subject export (ADR [0063](adr/0063-lgpd-data-subject-requests.md), `TODO(legal)`).
- Dependabot PRs merge on green CI; `laravel-rust` bumps go through [#205](https://github.com/luisfelipeluis49/actaz/issues/205).

## 2026-12-10 — Court filing bots
- Approved, "like the market": official API where available, otherwise browser automation with the lawyer's own credentials. See [#211](https://github.com/luisfelipeluis49/actaz/issues/211); ADR 0073 (no scraping) and ADR 0056 (custody) are amended by its ADR.
- A1 certificate custody only with firm opt-in and lawyer consent: per-firm envelope encryption, revocable, audited. Cloud A3 `signHash` is preferred.
- Safeguards beyond the market: per-act lawyer confirmation, rate limits, full audit, no CAPTCHA solving, no bypassing explicit court blocks. Fallback is assisted filing ([#212](https://github.com/luisfelipeluis49/actaz/issues/212)).

## 2026-12-10 — UI and milestones
- UI redesign mockups need owner approval before any code ([#207](https://github.com/luisfelipeluis49/actaz/issues/207)).
- Milestones reorganized into M7–M11 with exit criteria in each milestone description; owner checkpoint between milestones.
- Orchestration moves to Orca bots ([AGENTS.md §9](../AGENTS.md)).

## 2026-12-10 — Stylus/Kisso conformance
- Approved a wholesale refactor so the codebase follows [AGENTS.md §9](../AGENTS.md), tracked in [#231](https://github.com/luisfelipeluis49/actaz/issues/231), scheduled in M7.
- Hard goal: every Rust file in `src/` and `tests/` is 500 lines or fewer. Function length (over 40 lines since 2026-12-18; was 20) and nesting (over 2) are ratcheted: they may not grow, new code complies, no forced zero in M7.
- Exemptions, listed in the guard baseline with a reason: `tests/sealed_cases.rs`, `src/services/agents/gemini.rs`, `database/seeders/*`.
- `resources/js` pages are ratcheted and fixed in M8 during the design-system migration ([#209](https://github.com/luisfelipeluis49/actaz/issues/209)).
- Deadline code is moved only, with no logic change and no `rule_version` bump. Guard: [#232](https://github.com/luisfelipeluis49/actaz/issues/232).

## 2026-12-17 — Go migration reverted
- The Go migration (M6.5, [#258](https://github.com/luisfelipeluis49/actaz/issues/258)) is reverted. ActaZ stays on Laravel for Rust. The Go work is kept at tag `go-final`; its M6.5 issues and PRs are closed as not planned.
- The build-time problem that motivated it is solved in Rust instead: Cranelift for dev, tests and CI; LLVM only for milestone releases; kache; one integration test binary ([ADR 0077](adr/0077-cranelift-dev-builds-and-go-revert.md)).

## 2026-12-18 — Function length 40 lines, nesting 3 levels
- The Stylus function-length limit is 40 lines (was 20).
- Rust nesting limit is 3 brace levels inside a function body (was a written 2-indent rule, unchecked). The guard now ratchets it.
- `database/migrations/*` is exempt: applied migrations are history and are not refactored.
- Next: drive `src/` and `tests/` to zero functions over 40 lines and zero over 3 levels, largest first. TSX stays with M8 ([#209](https://github.com/luisfelipeluis49/actaz/issues/209)).

## 2026-12-19 — Codebase optimization closed
- Forge (non-LLVM rustc backend with a shared build cache) was evaluated against Cranelift + kache and rejected. Measured on the integration binary: cold 374 s vs 355 s, new worktree 284 s vs 182 s, one-file edit 136 s vs 246 s; all tests pass on both. Dev builds stay on Cranelift + kache.
- Stored procedures are not used for application logic; database functions and triggers stay limited to invariants (tenancy, append-only tables). The suggested SQL clean-up (query builder for plain CRUD, one helper per repeated statement such as the firm lock) was not scheduled.
- The codebase optimization (Go revert, Cranelift + kache, test seeding, style conformance #231/#341, foreign-key indexes #339) is complete. Work returns to the remaining M7 issues.

## 2026-12-23 — PDF engine, no AWS, crate split, NFS-e tax rules
- **PDF:** [blood-pdf](https://github.com/luisfelipeluis49/blood-pdf) replaces lambda-pdf as soon as it has a published release ([#467](https://github.com/luisfelipeluis49/actaz/issues/467), ADR [0088](adr/0088-pdf-engine.md)).
- **AWS is not used**, neither for PDFs nor for storage. This replaces "AWS S3 otherwise" of 2026-12-05: the Vault uses Laravel Cloud object storage or another S3-compatible store.
- **The `app` crate is split into several** in small steps. If a step does not make builds clearly faster, the work stops and is discussed again ([#466](https://github.com/luisfelipeluis49/actaz/issues/466)).
- **NFS-e:** the owner supplied Gemini's answers on the tax rules for 2026 and 2027. They are implemented in [#459](https://github.com/luisfelipeluis49/actaz/issues/459) after a check against the official documents, which win where they differ.
- **The agreed fee includes CBS and IBS.** The client pays exactly the agreed fee, and the note splits it instead of adding to it. The screens warn about this where a fee is typed (ADR [0086](adr/0086-nfse-issuance.md)).
- **Only the tax rules of 2027.** ActaZ does not ship before 2027, so national notes start with services of 2027-03-01, the day set by the Supreme Court agreement of 2026-12-21 (its full court still has to vote, ADR [0086](adr/0086-nfse-issuance.md)), and rules that existed only for 2026 are not kept.

## 2026-12-24 — Session limits end "remember me"
- A firm's idle limit and maximum session age also end "Manter conectado": the next page asks for the password and the second factor ([#476](https://github.com/luisfelipeluis49/actaz/issues/476), ADR [0062](adr/0062-user-lifecycle-revocation-sod.md)).

## 2026-12-24 — Withheld tax typed by hand
- **The 4.65% rule does not come back.** When ActaZ does not calculate a federal withholding, or a public body pays, a person types the amount on the draft invoice. Since #479 ActaZ calculates public bodies from the start of the 2027 rules, and a person can still type another amount. ActaZ never suggests it and never shows it as calculated ([#485](https://github.com/luisfelipeluis49/actaz/issues/485), ADR [0039](adr/0039-consolidated-invoicing.md)).

## 2026-12-25 — IP address and browser name of website visitors
- **Basis:** legitimate interest of the firm (LGPD art. 7 IX with art. 10): security of the site, protection against bots and fraud, technical audit. Not consent, and not Marco Civil art. 15 ([#510](https://github.com/luisfelipeluis49/actaz/issues/510)).
- **Period:** six months from the submission, then both values are erased and the consent evidence stays. A record of an incident or illegal act under investigation, or evidence for a contract, may stay longer on another basis; no new feature for that ([retention.md](domain/retention.md), [lia-site-forms.md](domain/lia-site-forms.md)).

## 2026-12-25 — Closing a case fills in the closing date
- A case that is closed or archived gets today's date when nobody typed another one ([#519](https://github.com/luisfelipeluis49/actaz/issues/519)). This replaces the decision of 2026-12-03 to leave the date empty: without a date the 5 years of retention never start. Cases that are already closed keep an empty date until a person gives it ([cases.md](domain/cases.md)).

## 2026-12-25 — One small server at Google Cloud
- Production runs on **one small server at Google Cloud in São Paulo** (2 GB of memory), with everything on it, instead of Laravel Cloud, which has no region in Brazil. The managed setup (Cloud Run and Cloud SQL) was rejected because of its price. Decisions and limits: ADR [0094](adr/0094-one-server.md).

## 2026-12-25 — WhatsApp: confidential cases and the registration of the number
- **Cases of the level `confidencial` leave the WhatsApp assistant** ([#519](https://github.com/luisfelipeluis49/actaz/issues/519)): their texts go neither to the language model nor to WhatsApp. The client still reads them in the portal, and the assistant says so without naming a case. This answers the question that ADR [0082](adr/0082-client-case-act-explanations.md) had left open. Rule and list of paths: ADR [0060](adr/0060-whatsapp-ai-assistant.md).
- **ActaZ registers the firm's number at Meta itself**, with a PIN that the person types and ActaZ keeps nowhere (ADR [0057](adr/0057-whatsapp-cloud-api-onboarding.md)).
