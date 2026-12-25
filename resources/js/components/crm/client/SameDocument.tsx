import { useRef, useState } from 'react';

import { contactTypes } from '../../../i18n/crm';
import { clientFormText as text } from '../../../i18n/crm-client';
import CheckLine from '../../law/cases/CheckLine';
import { textLinkClass } from '../../law/cases/links';
import { xsrfToken } from '../../law/tools/templates/shared';
import { Reveal } from '../../motion';
import { Notice } from '../../ui';

type KnownContact = { id: number; name: string; contact_type: string };

async function ask(document: string, contactId: number | null): Promise<KnownContact[]> {
    const response = await fetch('/erp/crm/contatos/mesmo-documento', {
        method: 'POST',
        credentials: 'same-origin',
        headers: { Accept: 'application/json', 'Content-Type': 'application/json', 'X-XSRF-TOKEN': xsrfToken() },
        body: JSON.stringify({ document, contact_id: contactId }),
    });
    return response.ok ? ((await response.json()) as { contacts: KnownContact[] }).contacts : [];
}

/** Asks once per number. The server asks again when the form is saved, so a failure here loses nothing. */
export function useSameDocument(contactId: number | null, stored: string) {
    const [known, setKnown] = useState<KnownContact[]>([]);
    const asked = useRef(stored);
    const forget = () => {
        asked.current = '';
        setKnown([]);
    };
    const look = async (typed: string) => {
        const document = typed.trim();
        if (document === asked.current) return;
        forget();
        asked.current = document;
        if (document === '' || document === stored) return;
        const contacts = await ask(document, contactId).catch(() => []);
        if (asked.current === document) setKnown(contacts);
    };
    return { known, look, forget };
}

type Props = { known: KnownContact[]; refused?: string; confirmed: boolean; onConfirm: (confirmed: boolean) => void };

/** The other contacts with the same CPF or CNPJ. Two records may be right, so the person can go on. */
export function SameDocumentNotice({ known, refused, confirmed, onConfirm }: Props) {
    if (known.length === 0 && !refused) return null;
    return (
        <Reveal>
            <Notice tone="warning" role={refused ? 'alert' : 'status'}>
                <p>{known.length > 0 ? text.known : text.knownUnnamed}</p>
                <ul className="mt-1">
                    {known.map(({ id, name, contact_type }) => (
                        <li key={id}>
                            <a
                                href={`/erp/crm/contacts/${id}`}
                                target="_blank"
                                rel="noreferrer"
                                className={textLinkClass}
                            >
                                {name}
                            </a>{' '}
                            ({contactTypes[contact_type] ?? contact_type})
                        </li>
                    ))}
                </ul>
                <CheckLine checked={confirmed} onChange={onConfirm} className="mt-3">
                    {text.confirmKnown}
                </CheckLine>
            </Notice>
        </Reveal>
    );
}
