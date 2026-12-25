import { router, useForm } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { formatIsoDateBR, formatTimestampBR } from '../../../i18n/cases';
import { type ConsentPurpose, consentPurposeLabels, contactStatuses, crm, retentionText } from '../../../i18n/crm';
import { clientFormText, contactKindText } from '../../../i18n/crm-client';
import { contactText as text, portalMailLabels } from '../../../i18n/crm-contact';
import { portalStrings } from '../../../i18n/portal';
import { unreadableText } from '../../../i18n/unreadable';
import { Badge, type BadgeTone, Button, Facts, Menu, Notice, Section, useConfirm } from '../../ui';

export interface Contact {
    id: number;
    name: string;
    email: string | null;
    phone: string | null;
    contact_person: string | null;
    is_company: boolean;
    contact_type: string;
    status: string;
    source: string;
    created_at: string;
    anonymized_at: string | null;
}

export interface Consent {
    purpose: ConsentPurpose;
    status: 'active' | 'revoked';
    revoked_at: string | null;
}

export type RetentionDue = { basis: 'lost_lead' | 'no_reply' | 'client_closed'; on: string } | null;
/** Where the e-mail of the last invitation stands in the outbox. */
export type InvitationMail = 'pending' | 'processing' | 'sent' | 'failed' | 'cancelled' | null;
export type PortalAccess = { status: string; invited_at: string | null; last_login_at: string | null } | null;

const linkClass =
    'ax-focus-ring rounded-sm underline decoration-border-strong underline-offset-2 hover:decoration-current';

function Reach({ href, children }: { href: string; children: ReactNode }) {
    return (
        <a href={href} className={linkClass}>
            {children}
        </a>
    );
}

/** Shortened on the server for a person who may not edit contacts. */
export interface Identity {
    document: string | null;
    document_to_review: string | null;
    address: string | null;
}

type DataProps = {
    contact: Contact;
    identity: Identity;
    subject: string | null;
    description: string | null;
    /** `subject` and `description`, when the stored text cannot be opened (#519). */
    unreadable: string[];
};

/** How to reach the person and what they asked for. */
export function ContactData({ contact, identity, subject, description, unreadable }: DataProps) {
    const lost = (field: string) => unreadable.includes(field) && unreadableText.placeholder;
    const { email, phone, status } = contact;
    const { document, document_to_review, address } = identity;
    return (
        <Section title={text.data}>
            <Facts
                columns={1}
                items={[
                    { label: clientFormText.kind, value: contactKindText(contact.is_company) },
                    {
                        label: text.document,
                        value: document ?? (document_to_review && text.documentToReview(document_to_review)),
                    },
                    { label: text.contactPerson, value: contact.contact_person },
                    { label: crm.email, value: email && <Reach href={`mailto:${email}`}>{email}</Reach> },
                    {
                        label: crm.phone,
                        value: phone && <Reach href={`tel:${phone.replace(/[^\d+]/g, '')}`}>{phone}</Reach>,
                    },
                    { label: text.address, value: address },
                    { label: crm.status, value: contactStatuses[status] ?? status },
                    { label: crm.subject, value: lost('subject') || subject },
                    {
                        label: crm.description,
                        value:
                            lost('description') ||
                            (description && <span className="whitespace-pre-wrap">{description}</span>),
                    },
                ]}
            />
        </Section>
    );
}

type PrivacyProps = { contactId: number; consents: Consent[]; canRevoke: boolean; retentionDue: RetentionDue };

function ConsentRow({ consent, onRevoke, busy }: { consent: Consent; onRevoke: (() => void) | false; busy: boolean }) {
    const { purpose, status, revoked_at } = consent;
    const label = consentPurposeLabels[purpose];
    return (
        <li className="py-2.5 first:pt-0">
            <div className="flex items-start justify-between gap-3">
                <p className="text-sm text-foreground">{label}</p>
                <Badge tone={status === 'active' ? 'success' : 'neutral'} role="status">
                    {status === 'active' ? crm.consentActive : crm.consentRevoked}
                </Badge>
            </div>
            {revoked_at && (
                <p className="mt-0.5 text-xs text-foreground-muted">{text.revokedOn(formatTimestampBR(revoked_at))}</p>
            )}
            {status === 'active' && onRevoke && (
                <Button
                    variant="ghost"
                    size="sm"
                    className="mt-1 -ml-3.5"
                    aria-label={`${crm.revoke}: ${label}`}
                    disabled={busy}
                    onClick={onRevoke}
                >
                    {text.revoke}
                </Button>
            )}
        </li>
    );
}

/** What the person has authorised (LGPD) and when the law has their data go. */
export function ContactPrivacy({ contactId, consents, canRevoke, retentionDue }: PrivacyProps) {
    const form = useForm({});
    const confirm = useConfirm();
    const revoke = async (purpose: ConsentPurpose) => {
        const sensitive = purpose === 'service_sensitive_data';
        const sure = await confirm({
            title: text.revokeTitle,
            description: [crm.revokeConfirm, sensitive && crm.revokeSensitiveConfirm].filter(Boolean).join(' '),
            confirmLabel: crm.revoke,
            tone: 'danger',
        });
        const options = { preserveScroll: true, preserveState: true };
        if (sure) form.delete(`/erp/crm/contacts/${contactId}/consents/${purpose}`, options);
    };
    return (
        <Section title={text.privacy}>
            {consents.length === 0 ? (
                <p className="text-sm text-foreground-muted">{crm.noConsents}</p>
            ) : (
                <ul className="divide-y divide-border">
                    {consents.map((consent) => (
                        <ConsentRow
                            key={consent.purpose}
                            consent={consent}
                            busy={form.processing}
                            onRevoke={canRevoke && (() => revoke(consent.purpose))}
                        />
                    ))}
                </ul>
            )}
            {retentionDue && (
                <p className="mt-3 border-t border-border pt-3 text-sm text-foreground-muted">
                    {text.erasureOn(retentionText[retentionDue.basis], formatIsoDateBR(retentionDue.on))}
                </p>
            )}
        </Section>
    );
}

const portal = portalStrings.erp;
const PORTAL_TONES: Record<string, BadgeTone> = { ativo: 'success', convidado: 'info', suspenso: 'warning' };

function usePortalActions(contactId: number) {
    const [busy, setBusy] = useState(false);
    const [refusal, setRefusal] = useState<string | null>(null);
    const confirm = useConfirm();
    const send = (action: 'convite' | 'suspender' | 'revogar') =>
        router.post(
            `/erp/crm/contacts/${contactId}/portal/${action}`,
            {},
            {
                preserveScroll: true,
                preserveState: true,
                onStart: () => {
                    setBusy(true);
                    setRefusal(null);
                },
                onError: (errors) => setRefusal(errors.portal ?? text.portalFailed),
                onFinish: () => setBusy(false),
            },
        );
    const revoke = async () => {
        const sure = await confirm({
            title: text.portalRevokeTitle,
            description: text.portalRevokeHint,
            confirmLabel: portal.revokeButton,
            tone: 'danger',
        });
        if (sure) send('revogar');
    };
    return { busy, refusal, send, revoke };
}

function PortalControls({ contactId, access }: { contactId: number; access: PortalAccess }) {
    const { busy, refusal, send, revoke } = usePortalActions(contactId);
    const suspendable = access?.status === 'convidado' || access?.status === 'ativo';
    return (
        <>
            {refusal && (
                <Notice tone="danger" role="alert" className="mt-4">
                    {refusal}
                </Notice>
            )}
            <div className="mt-4 flex items-center gap-1">
                <Button size="sm" variant="secondary" loading={busy} onClick={() => send('convite')}>
                    {access ? text.portalInviteAgain : text.portalInvite}
                </Button>
                {access && access.status !== 'revogado' && (
                    <Menu
                        label={text.portalActions}
                        items={[
                            suspendable && { label: portal.suspendButton, onSelect: () => send('suspender') },
                            { label: portal.revokeButton, tone: 'danger', onSelect: revoke },
                        ]}
                    />
                )}
            </div>
        </>
    );
}

function PortalState({ access, mail }: { access: PortalAccess; mail: InvitationMail }) {
    if (!access) return <p className="text-sm text-foreground-muted">{text.portalNone}</p>;
    const { status, last_login_at } = access;
    return (
        <Facts
            columns={1}
            items={[
                {
                    label: text.portalStatus,
                    value: <Badge tone={PORTAL_TONES[status]}>{portal.statusLabels[status] ?? status}</Badge>,
                },
                { label: text.portalMail, value: access.status === 'convidado' && mail && portalMailLabels[mail] },
                {
                    label: portal.lastLogin,
                    value: last_login_at ? formatTimestampBR(last_login_at) : portal.neverLoggedIn,
                },
            ]}
        />
    );
}

/** Client-portal invitation, suspension and revocation. */
export function ContactPortal({
    contact,
    access,
    mail = null,
}: {
    contact: Contact;
    access: PortalAccess;
    mail?: InvitationMail;
}) {
    const unavailable =
        (contact.anonymized_at && portal.contactAnonymized) || (!contact.email && portal.contactNoEmail);
    return (
        <Section title={portal.contactTitle}>
            {unavailable ? (
                <p className="text-sm text-foreground-muted">{unavailable}</p>
            ) : (
                <>
                    <PortalState access={access} mail={mail} />
                    {access?.status === 'convidado' && mail === 'failed' && (
                        <Notice tone="danger" className="mt-4">
                            {text.portalMailFailed}
                        </Notice>
                    )}
                    <PortalControls contactId={contact.id} access={access} />
                </>
            )}
        </Section>
    );
}
