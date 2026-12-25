import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { conflictText as text } from '../../i18n/crm';
import type { Hit, RestrictedSource } from './useConflictEditor';

/** What was compared: it decides the words, not the rows. */
export type ConflictSubject = 'opportunity' | 'legalCase';

const LINK = 'ax-focus-ring rounded-sm font-medium underline underline-offset-2';

const isRestricted = (source: Hit['source']): source is RestrictedSource => source in text.restricted;

/** The rows of each person, in the order of the report. */
function peopleOf(hits: Hit[]): Hit[][] {
    const people = new Map<number, Hit[]>();
    for (const hit of hits) people.set(hit.group, [...(people.get(hit.group) ?? []), hit]);
    return [...people.values()];
}

/** The case, the contact or the record of a row. The server sends only what the reader may open. */
function targetOf(hit: Hit): { href: string; label: string } | null {
    if (hit.case_id) {
        const label = [hit.title, hit.number].filter(Boolean).join(' · ') || text.openCase;
        return { href: `/erp/juridico/cases/${hit.case_id}`, label };
    }
    if (hit.contact_id) {
        return { href: `/erp/crm/contacts/${hit.contact_id}`, label: hit.contact_name ?? text.openContact };
    }
    if (hit.record_id) {
        return { href: `/erp/crm/registros-de-conflito/${hit.record_id}`, label: text.record(hit.record_id) };
    }
    return null;
}

function Place({ hit }: { hit: Hit }): ReactNode {
    if (isRestricted(hit.source)) return hit.cleared ? null : text.restricted[hit.source];
    const target = targetOf(hit);
    const isRecord = hit.source === 'former_lead_record' || hit.source === 'former_client_record';
    return (
        <>
            {text.source[hit.source]}{' '}
            {target ? (
                <Link href={target.href} className={LINK}>
                    {target.label}
                </Link>
            ) : (
                isRecord && `(${text.conflictRecord.toLowerCase()})`
            )}
        </>
    );
}

/** How the row matched: "Nome igual ao da parte contrária". */
function reasonOf({ kind, side, cleared }: Hit, subject: ConflictSubject): string {
    const match = kind && side && `${text.match[kind]} ${text[subject].side[side]}`;
    return [match, cleared && text.cleared].filter(Boolean).join(' · ');
}

/** What the reader can do about a row: mark its party as frequent. */
export type RowAction = (names: string[]) => ReactNode;

type RowProps = { hit: Hit; subject: ConflictSubject; action?: RowAction };

function Row({ hit, subject, action }: RowProps) {
    const reason = reasonOf(hit, subject);
    return (
        <li>
            <Place hit={hit} />
            {reason && <span className="block text-xs">{reason}</span>}
            {action && hit.markable && hit.markable.length > 0 && (
                <span className="mt-1.5 block">{action(hit.markable)}</span>
            )}
        </li>
    );
}

/** Who may be in conflict: each person once, with every place where their name was found. */
export function ConflictPeople({ hits, subject, action }: Omit<RowProps, 'hit'> & { hits: Hit[] }) {
    return (
        <ul className="mt-1.5 divide-y divide-current/15">
            {peopleOf(hits).map((rows) => (
                <li key={rows[0].group} className="py-2 [overflow-wrap:anywhere]">
                    <p className="font-medium">{rows[0].name || text.conflictRecord}</p>
                    <ul className={isRestricted(rows[0].source) ? undefined : 'mt-1 space-y-1.5'}>
                        {rows.map((hit, index) => (
                            <Row key={index} hit={hit} subject={subject} action={action} />
                        ))}
                    </ul>
                </li>
            ))}
        </ul>
    );
}
