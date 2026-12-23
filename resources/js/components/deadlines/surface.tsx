import { Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Notice, Section } from '../ui';

export { EmptyState, Notice, type NoticeTone } from '../ui';

/** Shared solid building blocks for the Law screens (prazos, publicações, Domicílio, vencimentos). */

/** The flash `status` from the server, announced politely. Renders nothing without one. */
export function FlashStatus({ className = 'mb-4' }: { className?: string }) {
    const { status } = usePage<{ status?: string }>().props;
    if (typeof status !== 'string' || status === '') {
        return null;
    }
    return (
        <Notice tone="success" role="status" className={className}>
            {status}
        </Notice>
    );
}

/** Text link styling for links inside content (tables, cards, banners). */
export const linkClass = 'ax-focus-ring rounded-sm font-medium text-primary underline-offset-2 hover:underline';

export function BackLink({ href, children }: { href: string; children: ReactNode }) {
    return (
        <p className="mb-4 text-sm">
            <Link href={href} className={linkClass}>
                {children}
            </Link>
        </p>
    );
}

/** The way back, for the quiet line above a page title (`ErpLayout`'s `lead`). */
export function LeadLink({ href, children }: { href: string; children: ReactNode }) {
    return (
        <Link href={href} className={linkClass}>
            {children}
        </Link>
    );
}

/** A titled card; `id` names the heading for links and `aria-labelledby`. */
export function SectionCard({
    id,
    ...rest
}: {
    id: string;
    title: ReactNode;
    description?: ReactNode;
    className?: string;
    children?: ReactNode;
}) {
    return <Section id={id} {...rest} />;
}

/** One term/value pair in a definition list. */
export function Detail({ term, wide, children }: { term: string; wide?: boolean; children: ReactNode }) {
    return (
        <div className={wide ? 'sm:col-span-2' : undefined}>
            <dt className="text-xs text-foreground-muted">{term}</dt>
            <dd className="mt-0.5 text-sm wrap-anywhere text-foreground">{children}</dd>
        </div>
    );
}

/** Error text under a control that is not wrapped in a FormField (radio groups, checkboxes). */
export function InlineError({ id, error, role }: { id: string; error?: string; role?: 'alert' }) {
    return error ? (
        <p id={id} role={role} className="mt-1 text-sm font-medium text-danger">
            {error}
        </p>
    ) : null;
}

/** Native radio/checkbox with the design-system accent and focus ring. */
export const choiceClass = 'ax-focus-ring size-4 shrink-0 accent-primary';
