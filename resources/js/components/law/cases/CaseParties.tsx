import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Avatar, Section } from '@/components/ui';

import { clientPoloLabels, labelFor } from '../../../i18n/cases';
import { unreadableText } from '../../../i18n/unreadable';
import { textLinkClass } from './links';
import { useMay } from './useMay';

export interface CaseClient {
    id: number;
    name: string;
    email: string | null;
    phone: string | null;
}

/** The client's name, leading to their page for whoever may open it. */
export function ClientName({ client, className }: { client: CaseClient; className?: string }) {
    if (!useMay('crm.contacts.view')) return <span className={className}>{client.name}</span>;
    return (
        <Link href={`/erp/crm/contacts/${client.id}`} className={className ?? textLinkClass}>
            {client.name}
        </Link>
    );
}

function Party({ side, name, role, children }: { side: string; name: string; role: ReactNode; children?: ReactNode }) {
    return (
        <div className="flex min-w-0 items-start gap-3.5">
            <Avatar name={name} size="md" />
            <div className="min-w-0 text-sm">
                <h3 className="text-[0.8125rem] text-foreground-muted">{side}</h3>
                <p className="mt-0.5 font-semibold text-foreground">{role}</p>
                {children}
            </div>
        </div>
    );
}

function Unknown({ side, children }: { side: string; children: string }) {
    return (
        <div className="text-sm">
            <h3 className="text-[0.8125rem] text-foreground-muted">{side}</h3>
            <p className="mt-0.5 text-foreground-muted">{children}</p>
        </div>
    );
}

const CONTACT = 'ax-focus-ring rounded-control text-foreground underline-offset-2 hover:underline';

function ClientParty({ client, polo }: { client: CaseClient; polo: string | null }) {
    const { email, phone } = client;
    return (
        <Party side="Cliente" name={client.name} role={<ClientName client={client} />}>
            {polo && <p className="mt-0.5 text-foreground-muted">{labelFor(clientPoloLabels, polo)}</p>}
            {(email || phone) && (
                <p className="mt-2 flex flex-wrap gap-x-4 gap-y-1">
                    {email && (
                        <a href={`mailto:${email}`} className={CONTACT}>
                            {email}
                        </a>
                    )}
                    {phone && (
                        <a href={`tel:${phone.replace(/[^+\d]/g, '')}`} className={`${CONTACT} tabular-nums`}>
                            {phone}
                        </a>
                    )}
                </p>
            )}
        </Party>
    );
}

/** Who the firm acts for in this case, and against whom. */
export default function CaseParties({
    client,
    opposingParty,
    unreadable = false,
    polo,
}: {
    client: CaseClient | null;
    opposingParty: string | null;
    /** A name is stored, but no key opens it (#519). */
    unreadable?: boolean;
    polo: string | null;
}) {
    return (
        <Section title="Cliente e partes" id="case-parties">
            <div className="grid gap-6 @2xl:grid-cols-2">
                {client ? (
                    <ClientParty client={client} polo={polo} />
                ) : (
                    <Unknown side="Cliente">Nenhum cliente vinculado a este caso.</Unknown>
                )}
                {opposingParty ? (
                    <Party side="Parte contrária" name={opposingParty} role={opposingParty} />
                ) : (
                    <Unknown side="Parte contrária">
                        {unreadable ? unreadableText.placeholder : 'Não informada.'}
                    </Unknown>
                )}
            </div>
        </Section>
    );
}
