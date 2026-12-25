import { useEffect, useRef } from 'react';

import { contactTypes, triageText } from '../../i18n/crm';
import { Button, buttonClasses, Notice } from '../ui';

const text = triageText.known;

export interface KnownContact {
    id: number;
    name: string;
    contact_type: string;
    matched_by: 'email' | 'phone' | 'document';
}

/** The answer to "is it this person?". Without one the server saves nothing. */
export type Decision = { existing_contact_id?: number; another_person?: boolean };

type Props = {
    question: string;
    /** `null` for who may add contacts but not read them. */
    contacts: KnownContact[] | null;
    busy: boolean;
    onDecide: (decision: Decision) => void;
};

function Known({ contact, busy, onDecide }: Omit<Props, 'question' | 'contacts'> & { contact: KnownContact }) {
    const { id, name, contact_type, matched_by } = contact;
    return (
        <li className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 py-2.5">
            <span className="min-w-0 [overflow-wrap:anywhere]">
                <span className="font-medium">{name}</span>
                <span className="block text-xs">
                    {contactTypes[contact_type] ?? contact_type} · {text[matched_by]}
                </span>
            </span>
            <span className="flex flex-wrap gap-2">
                <a
                    href={`/erp/crm/contacts/${id}`}
                    target="_blank"
                    rel="noreferrer"
                    aria-label={text.openLabel(name)}
                    className={buttonClasses('ghost', 'sm')}
                >
                    {text.open}
                </a>
                <Button
                    size="sm"
                    variant="secondary"
                    disabled={busy}
                    aria-label={text.addLabel(name)}
                    onClick={() => onDecide({ existing_contact_id: id })}
                >
                    {text.add}
                </Button>
            </span>
        </li>
    );
}

/** Asked before a lead with a known e-mail or phone is saved: the same person, or somebody else? */
export function KnownContacts({ question, contacts, busy, onDecide }: Props) {
    const box = useRef<HTMLDivElement>(null);
    // The question appears at the end of a long form, below what the person sees.
    useEffect(() => box.current?.focus(), []);
    return (
        <div ref={box} tabIndex={-1} data-question className="mt-6 outline-none">
            <Notice tone="warning" role="alert" title={text.title}>
                <p>{question}</p>
                <p>{contacts ? text.saved : text.hidden}</p>
                {contacts && contacts.length > 0 && (
                    <ul className="mt-1.5 divide-y divide-current/15">
                        {contacts.map((contact) => (
                            <Known key={contact.id} contact={contact} busy={busy} onDecide={onDecide} />
                        ))}
                    </ul>
                )}
                <Button
                    className="mt-3"
                    size="sm"
                    variant="secondary"
                    disabled={busy}
                    onClick={() => onDecide({ another_person: true })}
                >
                    {text.another}
                </Button>
            </Notice>
        </div>
    );
}
