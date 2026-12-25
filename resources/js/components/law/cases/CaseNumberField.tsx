import { type FocusEvent, useRef, useState } from 'react';

import { Reveal } from '@/components/motion';
import { Notice } from '@/components/ui';

import { sameNumberText as text } from '../../../i18n/case-access';
import { caseStatusLabels, labelFor } from '../../../i18n/cases';
import { xsrfToken } from '../tools/templates/shared';
import { type Errors, TextField } from './CaseFormFields';
import CheckLine from './CheckLine';
import { textLinkClass } from './links';

interface SameNumber {
    cases: { id: number; title: string; status: string }[];
    /** A case exists that the person may not see: what to say, and whom to ask. */
    hidden: string | null;
}

async function ask(caseNumber: string, caseId: number | null): Promise<SameNumber | null> {
    const response = await fetch('/erp/juridico/processos/mesmo-numero', {
        method: 'POST',
        credentials: 'same-origin',
        headers: { Accept: 'application/json', 'Content-Type': 'application/json', 'X-XSRF-TOKEN': xsrfToken() },
        body: JSON.stringify({ case_number: caseNumber, case_id: caseId }),
    });
    return response.ok ? ((await response.json()) as SameNumber) : null;
}

/** Asks once per number. The server asks again when the form is saved, so a failure here loses nothing. */
function useSameNumber(caseId: number | null, stored: string) {
    const [found, setFound] = useState<SameNumber | null>(null);
    const [confirmed, setConfirmed] = useState(false);
    const asked = useRef(stored);
    // Enter saves without leaving the field, so a tick given for one number must not count for the next.
    const forget = () => {
        asked.current = '';
        setFound(null);
        setConfirmed(false);
    };
    const look = async (number: string) => {
        if (number === asked.current) return;
        forget();
        asked.current = number;
        if (number === '' || number === stored) return;
        const answer = await ask(number, caseId).catch(() => null);
        if (asked.current === number) setFound(answer);
    };
    return { found, look, forget, confirmed, setConfirmed };
}

function Known({ cases }: { cases: SameNumber['cases'] }) {
    return (
        <>
            <p>{text.known}</p>
            <ul className="mt-1">
                {cases.map(({ id, title, status }) => (
                    <li key={id}>
                        <a
                            href={`/erp/juridico/cases/${id}`}
                            target="_blank"
                            rel="noreferrer"
                            className={textLinkClass}
                        >
                            {title}
                        </a>{' '}
                        ({labelFor(caseStatusLabels, status)})
                    </li>
                ))}
            </ul>
        </>
    );
}

type NoticeProps = {
    found: SameNumber | null;
    refused?: string;
    confirmed: boolean;
    onConfirm: (confirmed: boolean) => void;
};

function SameNumberNotice({ found, refused, confirmed, onConfirm }: NoticeProps) {
    const known = found?.cases ?? [];
    const hidden = found?.hidden ?? (known.length === 0 ? refused : null);
    if (known.length === 0 && !hidden) return null;
    return (
        <Reveal>
            <Notice tone="warning" role={refused ? 'alert' : 'status'} className="mt-3">
                {known.length > 0 && <Known cases={known} />}
                {hidden && <p>{hidden}</p>}
                <CheckLine
                    checked={confirmed}
                    onChange={onConfirm}
                    invalid={Boolean(refused) && !confirmed}
                    className="mt-3"
                >
                    {text.confirm}
                </CheckLine>
                {confirmed && <input type="hidden" name="confirm_same_number" value="1" />}
            </Notice>
        </Reveal>
    );
}

/** The CNJ number, with a word about the other cases that have it. The person may still use it. */
export default function CaseNumberField({
    caseId,
    stored,
    errors,
}: {
    caseId: number | null;
    stored: string;
    errors: Errors;
}) {
    const { found, look, forget, confirmed, setConfirmed } = useSameNumber(caseId, stored);
    const [answered, setAnswered] = useState<Errors | null>(null);
    const refused = answered === errors ? undefined : errors.confirm_same_number;
    const retype = () => {
        forget();
        setAnswered(errors);
    };
    return (
        <div className="md:col-span-2">
            <TextField
                name="case_number"
                label="Número CNJ"
                errors={refused && !confirmed ? { ...errors, case_number: text.unconfirmed } : errors}
                hint="Formato NNNNNNN-DD.AAAA.J.TR.OOOO. Deixe em branco se o processo ainda não foi distribuído."
                autoComplete="off"
                placeholder="0000000-00.0000.0.00.0000"
                defaultValue={stored}
                onChange={retype}
                onBlur={(event: FocusEvent<HTMLInputElement>) => look(event.currentTarget.value.trim())}
            />
            <SameNumberNotice found={found} refused={refused} confirmed={confirmed} onConfirm={setConfirmed} />
        </div>
    );
}
