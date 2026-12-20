import { Link } from '@inertiajs/react';

import { formatAuthorityDate, legalAuthoritiesText as authText } from '../../i18n/legalAuthorities';
import { legislationText } from '../../i18n/legislation';
import { OfficialSourceLink, ValidityBadge, ValidityWarning } from '../law/authorities/AuthorityBits';
import { validityWarningFor } from '../law/authorities/validity';
import type { CitationItem } from './session-types';

const chipClass =
    'ax-focus-ring inline-block rounded-control border border-info/40 bg-info-subtle px-2.5 py-1 text-xs font-medium text-info-emphasis hover:underline';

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

function AuthorityCitation({ citation }: { citation: CitationItem }) {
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
            className="rounded-control border border-border bg-surface-subtle p-3"
        >
            <Link
                href={citation.href}
                className="ax-focus-ring rounded-sm text-sm font-medium text-primary hover:underline"
            >
                {citation.label}
            </Link>
            <ProvenanceRow citation={citation} />
            {warning && <ValidityWarning message={warning} className="mt-2" />}
        </li>
    );
}

function InternalCitations({ citations }: { citations: CitationItem[] }) {
    return (
        <ul className="flex flex-wrap gap-2">
            {citations.map((citation) => (
                <li key={citation.ref_key} data-citation={citation.ref_key}>
                    <Link href={citation.href} className={chipClass}>
                        {citation.label}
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
    citations: CitationItem[];
    label: string;
    reminder: string;
}) {
    return (
        <div className="space-y-2">
            <ul aria-label={label} className="space-y-2">
                {citations.map((citation) => (
                    <AuthorityCitation key={citation.ref_key} citation={citation} />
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
    const internal = citations.filter((c) => !hasAuthorityProvenance(c));
    const legislation = citations.filter(isLegislationCitation);
    const authorities = citations.filter((c) => hasAuthorityProvenance(c) && !isLegislationCitation(c));
    return (
        <div className="space-y-2 pt-2" data-citation-list>
            {title && <h4 className="text-xs font-semibold text-foreground-muted uppercase">{title}</h4>}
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
