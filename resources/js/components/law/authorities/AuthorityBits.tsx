import type { ReactNode } from 'react';

import { legalAuthoritiesText as text } from '../../../i18n/legalAuthorities';
import { Badge, cn } from '../../ui';
import { resolveValidity, safeHttpsUrl } from './validity';

/** Validity badge that never claims "Vigente" without a recorded verification time. */
export function ValidityBadge({
    status,
    checkedAt,
    className,
}: {
    status: string | null | undefined;
    checkedAt: string | null | undefined;
    className?: string;
}) {
    const validity = resolveValidity(status, checkedAt);
    return (
        <Badge tone={validity.tone} dot data-validity={validity.key} className={className}>
            <span className="sr-only">{text.validity.label}: </span>
            {validity.label}
        </Badge>
    );
}

/** External link to the court's official page, rendered only for safe `https://` URLs. */
export function OfficialSourceLink({
    url,
    children = text.officialSource,
    className,
    fallback = null,
}: {
    url: string | null | undefined;
    children?: ReactNode;
    className?: string;
    fallback?: ReactNode;
}) {
    const safe = safeHttpsUrl(url);
    if (!safe) return <>{fallback}</>;
    return (
        <a
            href={safe}
            target="_blank"
            rel="noopener noreferrer"
            data-official-source
            className={cn(
                'ax-focus-ring inline-flex items-center gap-1 rounded-sm font-medium text-primary underline-offset-2 hover:underline',
                className,
            )}
        >
            {children}
            <span aria-hidden="true">↗</span>
            <span className="sr-only"> {text.opensInNewTab}</span>
        </a>
    );
}

/** Solid warning callout for cancelled, superseded or unverified authorities. */
export function ValidityWarning({
    message,
    className,
    role = 'alert',
}: {
    message: string;
    className?: string;
    /** Use `note` inside long lists so they do not fire many simultaneous live-region alerts. */
    role?: 'alert' | 'note';
}) {
    return (
        <p
            role={role}
            data-validity-warning
            className={cn(
                'rounded-control border border-warning/40 bg-warning-subtle px-3 py-2 text-xs font-medium text-warning-emphasis',
                className,
            )}
        >
            {message}
        </p>
    );
}

/** Court + kind badges shared by the list and the detail header. */
export function CourtKindBadges({ court, kindLabel }: { court: string; kindLabel: string }) {
    return (
        <>
            <Badge tone="info">{court}</Badge>
            <Badge tone="neutral">{kindLabel}</Badge>
        </>
    );
}
