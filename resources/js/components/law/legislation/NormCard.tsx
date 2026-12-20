import { Link } from '@inertiajs/react';

import { legalAuthoritiesText as authText } from '../../../i18n/legalAuthorities';
import { legislationText as text } from '../../../i18n/legislation';
import { Badge, Card } from '../../ui';
import { OfficialSourceLink, ValidityBadge, ValidityWarning } from '../authorities/AuthorityBits';
import { previewText, validityWarningFor } from '../authorities/validity';
import type { NormListItem } from './types';

/** Type + code badges shared by the list card and the detail header. */
export function NormTypeBadges({ typeLabel, code }: { typeLabel: string; code: string }) {
    return (
        <>
            <Badge tone="info">{typeLabel}</Badge>
            {code && (
                <Badge tone="neutral" data-norm-code>
                    {code}
                </Badge>
            )}
        </>
    );
}

/** The warning for a norm: the server's text, or the Planalto fallback when validity is unconfirmed. */
export function normWarning(norm: {
    validity_status: string;
    validity_checked_at: string | null;
    validity_warning: string | null;
}): string | null {
    return validityWarningFor(
        norm.validity_status,
        norm.validity_checked_at,
        norm.validity_warning,
        text.unverifiedFallbackWarning,
    );
}

function NormMeta({ norm }: { norm: NormListItem }) {
    return (
        <ul className="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-foreground-muted">
            <li className="font-mono break-all" data-norm-urn>
                {text.urn(norm.urn)}
            </li>
            <li className="tabular-nums" data-retrieved-at>
                {authText.retrievedOn(norm.fetched_on_br)}
            </li>
            <li>
                <OfficialSourceLink
                    url={norm.source_url}
                    fallback={<span className="text-foreground-muted">{authText.noSafeSource}</span>}
                />
            </li>
        </ul>
    );
}

/** One federal norm in the list: badges, linked title, ementa preview, warning and provenance. */
export function NormCard({ norm }: { norm: NormListItem }) {
    const titleId = `norm-${norm.id}-title`;
    const warning = normWarning(norm);
    return (
        <Card as="article" aria-labelledby={titleId} data-norm={norm.id} className="space-y-3 p-5">
            <div className="flex flex-wrap items-center gap-2">
                <NormTypeBadges typeLabel={norm.norm_type_label} code={norm.code} />
                <ValidityBadge status={norm.validity_status} checkedAt={norm.validity_checked_at} />
            </div>
            <h3 id={titleId} className="font-serif text-lg leading-snug text-foreground">
                <Link href={norm.href} className="ax-focus-ring rounded-sm font-semibold hover:underline">
                    {norm.title}
                </Link>
            </h3>
            {norm.ementa && (
                <p className="text-sm leading-relaxed text-foreground" data-ementa-preview>
                    {previewText(norm.ementa)}
                </p>
            )}
            {warning && <ValidityWarning message={warning} role="note" />}
            <NormMeta norm={norm} />
        </Card>
    );
}
