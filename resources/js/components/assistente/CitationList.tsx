import { Link } from '@inertiajs/react';

import { formatAuthorityDate, legalAuthoritiesText as authText } from '../../i18n/legalAuthorities';
import { legislationText } from '../../i18n/legislation';
import { OfficialSourceLink, ValidityBadge, ValidityWarning } from '../law/authorities/AuthorityBits';
import { validityWarningFor } from '../law/authorities/validity';
import type { CitationItem } from './session-types';

const chipClass =
    'ax-focus-ring inline-flex max-w-full items-center gap-1.5 rounded-pill bg-foreground/6 py-1 pr-3 pl-1 text-xs font-medium text-foreground transition-colors duration-150 hover:bg-foreground/12';

/** A source with the number it has in the answer. */
type Numbered = { citation: CitationItem; position: number };

function Position({ children }: { children: number }) {
    return (
        <span
            aria-hidden="true"
            className="grid h-4.5 min-w-4.5 shrink-0 place-items-center rounded-full bg-surface px-1 text-[0.6875rem] leading-none text-foreground tabular-nums"
        >
            {children}
        </span>
    );
}

const LEGISLATION_KINDS = new Set(['federal_norm', 'federal_norm_article']);

/** Federal norms and articles from `buscar_norma` / `ler_artigo` (#216). */
export function isLegislationCitation(citation: CitationItem): boolean {
    return LEGISLATION_KINDS.has(citation.kind);
}

/** A citation carries authority provenance when the tool attached any official-source metadata. */
export function hasAuthorityProvenance(citation: CitationItem): boolean {
    return (
        citation.kind === 'legal_authority' ||
        isLegislationCitation(citation) ||
        Boolean(citation.source_url || citation.retrieved_at || citation.validity_status || citation.validity_warning)
    );
}

function ProvenanceRow({ citation }: { citation: CitationItem }) {
    return (
        <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-foreground-muted">
            <ValidityBadge status={citation.validity_status} checkedAt={citation.validity_checked_at} />
            {citation.retrieved_at && (
                <span data-retrieved-at>{authText.retrievedOn(formatAuthorityDate(citation.retrieved_at))}</span>
            )}
            <OfficialSourceLink url={citation.source_url} />
        </div>
    );
}

function AuthorityCitation({ citation, position }: Numbered) {
    const legislation = isLegislationCitation(citation);
    const warning = validityWarningFor(
        citation.validity_status,
        citation.validity_checked_at,
        citation.validity_warning,
        legislation ? legislationText.unverifiedFallbackWarning : authText.unverifiedFallbackWarning,
    );
    return (
        <li
            data-citation={citation.ref_key}
            data-authority-citation
            data-legislation-citation={legislation || undefined}
            className="rounded-xl bg-foreground/5 p-3"
        >
            <span className="flex items-start gap-1.5">
                <Position>{position}</Position>
                <Link
                    href={citation.href}
                    className="ax-focus-ring rounded-sm text-[0.8125rem] leading-[1.125rem] font-medium text-foreground underline-offset-2 hover:underline"
                >
                    {citation.label}
                </Link>
            </span>
            <ProvenanceRow citation={citation} />
            {warning && <ValidityWarning message={warning} className="mt-2" />}
        </li>
    );
}

function InternalCitations({ citations }: { citations: Numbered[] }) {
    return (
        <ul className="flex flex-wrap gap-1.5">
            {citations.map(({ citation, position }) => (
                <li key={citation.ref_key} data-citation={citation.ref_key} className="max-w-full">
                    <Link href={citation.href} className={chipClass}>
                        <Position>{position}</Position>
                        <span className="truncate">{citation.label}</span>
                    </Link>
                </li>
            ))}
        </ul>
    );
}

function AuthorityCitations({
    citations,
    label,
    reminder,
}: {
    citations: Numbered[];
    label: string;
    reminder: string;
}) {
    return (
        <div className="space-y-2">
            <ul aria-label={label} className="space-y-2">
                {citations.map((numbered) => (
                    <AuthorityCitation key={numbered.citation.ref_key} {...numbered} />
                ))}
            </ul>
            <p role="note" data-oab-reminder className="text-xs text-foreground-muted">
                {reminder}
            </p>
        </div>
    );
}

/**
 * The run's verified citations, shared by the Assistente session and the audit view. Internal ERP
 * records stay as chips; STF/STJ authorities and federal legislation show validity, retrieval date
 * and the official source.
 */
export function CitationList({ citations, title }: { citations: CitationItem[]; title?: string }) {
    if (citations.length === 0) return null;
    const numbered = citations.map((citation, i) => ({ citation, position: i + 1 }));
    const internal = numbered.filter(({ citation }) => !hasAuthorityProvenance(citation));
    const legislation = numbered.filter(({ citation }) => isLegislationCitation(citation));
    const authorities = numbered.filter(
        ({ citation }) => hasAuthorityProvenance(citation) && !isLegislationCitation(citation),
    );
    return (
        <div className="space-y-2" data-citation-list>
            {title && <h4 className="text-xs font-medium text-foreground-muted">{title}</h4>}
            {internal.length > 0 && <InternalCitations citations={internal} />}
            {authorities.length > 0 && (
                <AuthorityCitations
                    citations={authorities}
                    label={authText.citations.authorityTitle}
                    reminder={authText.oabReminder}
                />
            )}
            {legislation.length > 0 && (
                <AuthorityCitations
                    citations={legislation}
                    label={legislationText.citationsTitle}
                    reminder={legislationText.oabReminder}
                />
            )}
        </div>
    );
}
