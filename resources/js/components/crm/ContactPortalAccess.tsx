import { Form } from '@inertiajs/react';
import { formatTimestampBR } from '../../i18n/cases';
import { portalStrings } from '../../i18n/portal';
import { crmButton } from './Fields';

export type PortalAccess = { status: string; invited_at: string | null; last_login_at: string | null } | null;

type Contact = { id: number; email: string | null; anonymized_at: string | null };

function PortalAction({ contactId, action, label }: { contactId: number; action: string; label: string }) {
    return (
        <Form
            method="post"
            action={`/erp/crm/contacts/${contactId}/portal/${action}`}
            options={{ preserveScroll: true }}
        >
            <button type="submit" className={crmButton}>
                {label}
            </button>
        </Form>
    );
}

function AccessSummary({ access }: { access: NonNullable<PortalAccess> }) {
    return (
        <div className="space-y-1 text-sm text-foreground-muted">
            <p>
                Situação:{' '}
                <strong className="text-foreground">
                    {portalStrings.erp.statusLabels[access.status] ?? access.status}
                </strong>
            </p>
            <p className="text-xs text-foreground-muted">
                {portalStrings.erp.lastLogin}:{' '}
                {access.last_login_at ? formatTimestampBR(access.last_login_at) : portalStrings.erp.neverLoggedIn}
            </p>
        </div>
    );
}

function PortalControls({ contact, access }: { contact: Contact; access: PortalAccess }) {
    const suspendable = access && (access.status === 'convidado' || access.status === 'ativo');
    return (
        <>
            {access && <AccessSummary access={access} />}
            <div className="flex flex-wrap gap-2">
                <PortalAction contactId={contact.id} action="convite" label={portalStrings.erp.inviteButton} />
                {suspendable && (
                    <PortalAction contactId={contact.id} action="suspender" label={portalStrings.erp.suspendButton} />
                )}
                {access && access.status !== 'revogado' && (
                    <PortalAction contactId={contact.id} action="revogar" label={portalStrings.erp.revokeButton} />
                )}
            </div>
        </>
    );
}

/** Client-portal invitation, suspension and revocation for one contact. */
export function ContactPortalAccess({ contact, access }: { contact: Contact; access: PortalAccess }) {
    let body = <PortalControls contact={contact} access={access} />;
    if (contact.anonymized_at)
        body = <p className="text-sm text-foreground-muted">{portalStrings.erp.contactAnonymized}</p>;
    else if (!contact.email) body = <p className="text-sm text-foreground-muted">{portalStrings.erp.contactNoEmail}</p>;
    return (
        <section
            aria-labelledby="contact-portal-heading"
            className="space-y-3 rounded-card border border-border bg-surface p-5 text-foreground shadow-elev-1"
        >
            <h2 id="contact-portal-heading" className="font-serif text-xl leading-tight text-foreground">
                {portalStrings.erp.contactTitle}
            </h2>
            {body}
        </section>
    );
}
