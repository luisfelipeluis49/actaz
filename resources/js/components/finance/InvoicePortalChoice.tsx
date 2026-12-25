import { router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { formatTimestampBR } from '../../i18n/cases';
import { portalStrings } from '../../i18n/portal';
import CheckLine from '../law/cases/CheckLine';
import { Button, Notice } from '../ui';

const t = portalStrings.erp.invoice;

export type PortalChoice = {
    url: string;
    /** `null` while the invoice is not in the portal. */
    shown_since: string | null;
    /** Whether the client may sign in to read it. */
    client_has_access: boolean;
    can_show: boolean;
};

type FieldProps = { value: boolean; error?: string; onChange: (checked: boolean) => void };

/** The choice at the issue of an invoice. Never ticked in advance. */
export function ShowInPortalField({ value, error, onChange }: FieldProps) {
    return (
        <div className="py-1">
            <CheckLine checked={value} onChange={onChange} hint={t.showHint} invalid={Boolean(error)}>
                {t.show}
            </CheckLine>
            {error && (
                <p role="alert" className="mt-1 text-sm font-medium text-danger">
                    {error}
                </p>
            )}
        </div>
    );
}

type Feedback = { status?: string | null; errors?: { show_in_portal?: string } };

function standing({ shown_since, client_has_access }: PortalChoice) {
    if (!shown_since) return t.hidden;
    const when = formatTimestampBR(shown_since);
    return client_has_access ? t.shownSince(when) : t.shownWithoutAccess(when);
}

/** The same choice on the page of an issued invoice, which has no layout to show the answer of the server. */
export function InvoicePortalChoice({ portal }: { portal: PortalChoice }) {
    const { status, errors } = usePage<Feedback>().props;
    const [saving, setSaving] = useState(false);
    const isShown = portal.shown_since !== null;
    const save = () =>
        router.put(
            portal.url,
            { show_in_portal: !isShown },
            { preserveScroll: true, onStart: () => setSaving(true), onFinish: () => setSaving(false) },
        );
    if (!isShown && !portal.can_show) return null;
    return (
        <section aria-label={t.show} className="space-y-3 rounded-control border border-border p-3 text-sm">
            <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2">
                <p className="tabular-nums">{standing(portal)}</p>
                <Button variant="secondary" size="sm" onClick={save} loading={saving} loadingLabel={t.saving}>
                    {isShown ? t.hide : t.show}
                </Button>
            </div>
            {status && (
                <Notice tone="success" role="status">
                    {status}
                </Notice>
            )}
            {errors?.show_in_portal && (
                <Notice tone="danger" role="alert">
                    {errors.show_in_portal}
                </Notice>
            )}
        </section>
    );
}
