import { Link } from '@inertiajs/react';

import { clientCasesText as text } from '../../../i18n/crm-contact';
import { missingCaseNumber } from '../../../i18n/unreadable';
import CaseStatusBadge from '../../erp/CaseStatusBadge';
import { textLinkClass } from '../../law/cases/links';
import LongList from '../../law/cases/LongList';
import SealedBadge from '../../law/SealedBadge';
import { buttonClasses, Section } from '../../ui';
import type { Contact } from './ContactAside';

export interface ClientCase {
    id: number;
    title: string;
    case_number: string | null;
    has_unreadable_text?: boolean;
    status: string;
    is_sealed: boolean;
}

function CaseLine({ row }: { row: ClientCase }) {
    return (
        <li className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 py-2.5 text-sm">
            <div className="min-w-0">
                <Link href={`/erp/juridico/cases/${row.id}`} className={textLinkClass}>
                    {row.title}
                </Link>
                <p className="mt-0.5 text-xs text-foreground-muted tabular-nums">
                    {row.case_number ?? missingCaseNumber(row.has_unreadable_text)}
                </p>
            </div>
            <div className="flex flex-wrap items-center gap-2">
                {row.is_sealed && <SealedBadge />}
                <CaseStatusBadge status={row.status} />
            </div>
        </li>
    );
}

/** The client's cases that the person may open (#519). A lead has none yet: its opportunity is won first. */
export function ClientCases({
    contact,
    cases,
    canCreate,
}: {
    contact: Contact;
    cases: ClientCase[];
    canCreate: boolean;
}) {
    const isClient = contact.contact_type === 'client';
    if (!isClient && cases.length === 0) return null;
    const mayCreate = canCreate && isClient && !contact.anonymized_at;
    return (
        <Section
            title={text.title}
            id="client-cases"
            actions={
                mayCreate && (
                    <Link
                        href={`/erp/juridico/processos/novo?cliente=${contact.id}`}
                        className={buttonClasses('secondary', 'sm')}
                    >
                        {text.create}
                    </Link>
                )
            }
        >
            {cases.length === 0 ? (
                <p className="text-sm text-foreground-muted">{text.none}</p>
            ) : (
                <LongList items={cases} className="-my-2.5 divide-y divide-border">
                    {(row) => <CaseLine key={row.id} row={row} />}
                </LongList>
            )}
        </Section>
    );
}
