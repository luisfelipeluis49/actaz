import { type ComponentProps, type ReactNode, useState } from 'react';

import { Input } from '../../ui';
import { labelClass } from '../AdmUi';

/** Field helpers for /adm/site-identity. Control ids equal the submitted field names. */

/** Always-mounted error slot (`{name}-error`), so screen readers announce a new message. */
export function FieldError({ name, children }: { name: string; children: ReactNode }) {
    return (
        <div id={`${name}-error`} role="alert" className="text-sm font-medium text-danger">
            {children}
        </div>
    );
}

export function IdentityField({
    name,
    label,
    error,
    ...input
}: ComponentProps<'input'> & { name: string; label: string; error?: string }) {
    return (
        <div className="space-y-1">
            <label className={`block ${labelClass}`} htmlFor={name}>
                {label}
            </label>
            <Input
                {...input}
                id={name}
                name={name}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? `${name}-error` : undefined}
            />
            <FieldError name={name}>{error}</FieldError>
        </div>
    );
}

/**
 * The revision that the fields of a form were loaded with. After a refused save the server sends the newer one, while
 * the fields still hold the old values, so only a save of this form moves it on.
 */
export function useFormRevision(loaded: number) {
    const [revision, setRevision] = useState(loaded);
    return { revision, onSuccess: () => setRevision((current) => current + 1) };
}

/** Sends the revision and shows the refusal of an outdated form. */
export function RevisionField({ revision, error }: { revision: number; error?: string }) {
    return (
        <>
            <input type="hidden" name="revision" value={String(revision)} />
            <FieldError name="revision">{error}</FieldError>
        </>
    );
}

export function ExternalLink({ href, children }: { href: string; children: ReactNode }) {
    return (
        <a
            className="ax-focus-ring rounded-control font-medium text-foreground underline"
            href={href}
            target="_blank"
            rel="noreferrer"
        >
            {children}
        </a>
    );
}

/** Width of the identity and settings cards (solid: dense forms never use glass). */
export const cardWidth = 'max-w-2xl';

/** Card frame for the forms that have no heading of their own. */
export const formCard = `${cardWidth} rounded-card border border-border bg-surface p-5 text-foreground shadow-elev-1`;
