import { Link } from '@inertiajs/react';

import { formatAuthorityDate, legalAuthoritiesText as text } from '../../../i18n/legalAuthorities';
import { Card } from '../../ui';
import { CourtKindBadges, OfficialSourceLink, ValidityBadge, ValidityWarning } from './AuthorityBits';
import type { AuthorityListItem } from './types';
import { previewText, validityWarningFor } from './validity';

function AuthorityMeta({ authority }: { authority: AuthorityListItem }) {
    return (
        <ul className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-foreground-muted">
            {authority.edition && <li>{text.edition(authority.edition)}</li>}
            <li className="tabular-nums">{text.publishedOn(formatAuthorityDate(authority.published_on))}</li>
            <li className="tabular-nums" data-retrieved-at>
                {text.retrievedOn(formatAuthorityDate(authority.retrieved_at))}
            </li>
            <li>
                <OfficialSourceLink
                    url={authority.source_url}
                    fallback={<span className="text-foreground-muted">{text.noSafeSource}</span>}
                />
            </li>
        </ul>
    );
}

/** One corpus entry in the list: badges, linked identifier/title, enunciado preview and provenance. */
export function AuthorityCard({ authority }: { authority: AuthorityListItem }) {
    const titleId = `authority-${authority.id}-title`;
    const warning = validityWarningFor(
        authority.validity_status,
        authority.validity_checked_at,
        authority.validity_warning,
    );
    return (
        <Card as="article" aria-labelledby={titleId} data-authority={authority.id} className="space-y-3 p-5">
            <div className="flex flex-wrap items-center gap-2">
                <CourtKindBadges court={authority.court} kindLabel={authority.kind_label} />
                <ValidityBadge status={authority.validity_status} checkedAt={authority.validity_checked_at} />
            </div>
            <h3 id={titleId} className="font-serif text-lg leading-snug text-foreground">
                <Link href={authority.href} className="ax-focus-ring rounded-sm hover:underline">
                    <span className="font-semibold">{authority.identifier}</span>
                    {authority.title && <span className="text-foreground-muted"> — {authority.title}</span>}
                </Link>
            </h3>
            <p className="text-sm leading-relaxed text-foreground" data-enunciado-preview>
                {previewText(authority.enunciado)}
            </p>
            {warning && <ValidityWarning message={warning} role="note" />}
            <AuthorityMeta authority={authority} />
        </Card>
    );
}
