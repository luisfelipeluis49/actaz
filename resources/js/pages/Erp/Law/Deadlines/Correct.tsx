import { Head, Link } from '@inertiajs/react';
import { type FormEvent, useRef, useState } from 'react';

import { CountsFrom, Group, InternalOffsetField, WhatItIs } from '../../../../components/deadlines/create/CreateFields';
import {
    correctionData,
    type CurrentDates,
    type StoredFacts,
    storedTriggers,
} from '../../../../components/deadlines/create/correction';
import type { CaseOption, CourtOption } from '../../../../components/deadlines/create/options';
import { PreviewPanel } from '../../../../components/deadlines/create/PreviewPanel';
import { useDeadlineFacts } from '../../../../components/deadlines/create/useDeadlineCreateForm';
import { formatPlainDateBR } from '../../../../components/deadlines/calculation';
import { Refusal, useFocusOnError, WIDE } from '../../../../components/deadlines/FormDialog';
import { HandDateGivesWay } from '../../../../components/deadlines/HandDateGivesWay';
import { ReasonField } from '../../../../components/deadlines/show/ChangeDialogs';
import { deadlinePath } from '../../../../components/deadlines/show/types';
import { LeadLink, Notice } from '../../../../components/deadlines/surface';
import { previewFatalDate } from '../../../../components/deadlines/useCalculationPreview';
import { Button, buttonClasses } from '../../../../components/ui';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    current: CurrentDates;
    /** Why it can't be corrected (filed, completed or cancelled), or `null`. */
    refusal: string | null;
    /** Opened from the list of civil counts in criminal cases: the criminal count is already chosen. */
    criminal_count: boolean;
    facts: StoredFacts;
    courts: CourtOption[];
    legal_case: CaseOption;
}

function useCorrection({ current, facts, criminal_count, legal_case }: Props) {
    const f = useDeadlineFacts([legal_case], correctionData(legal_case.id, facts, criminal_count), current.id);
    // The revision this form was opened on. A refusal brings fresh props but keeps what was typed for the old deadline.
    const [opened] = useState(current.revision);
    // The date on the screen is the date that is saved: an old preview confirms nothing.
    const confirmed = f.live.busy ? null : previewFatalDate(f.live.preview);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        f.form.transform((values) => ({
            ...f.payload(values),
            seen_revision: opened,
            confirmed_fatal_deadline: confirmed,
        }));
        f.form.put(`${deadlinePath(current.id)}/correcao`);
    };
    return { ...f, confirmed, submit, triggers: storedTriggers(f.triggers, facts) };
}

type Correction = ReturnType<typeof useCorrection>;

/** A deadline stays in its case; the way out of a wrong one is said here. */
function CaseLine({ legal_case: { case_number, title } }: Pick<Props, 'legal_case'>) {
    return (
        <div className={`${WIDE} min-w-0 text-sm`}>
            <p className="font-medium">Processo</p>
            <p className="mt-1 wrap-anywhere">{case_number ? `${case_number} — ${title}` : title}</p>
            <p className="mt-1 text-foreground-muted">
                Se o prazo é de outro processo, cancele este e cadastre um novo no processo certo.
            </p>
        </div>
    );
}

function CurrentDate({ current, confirmed }: { current: CurrentDates; confirmed: string | null }) {
    const now = formatPlainDateBR(current.fatal_deadline);
    return (
        <Notice tone="info" role="note">
            <p className="tabular-nums">
                Prazo fatal em vigor: <strong className="font-semibold">{now}</strong>.
                {confirmed && confirmed !== current.fatal_deadline && (
                    <> Ao salvar, passa para {formatPlainDateBR(confirmed)}.</>
                )}
                {confirmed === current.fatal_deadline && <> A nova contagem dá a mesma data.</>}
            </p>
            {current.set_by_hand && <HandDateGivesWay className="mt-1" saving="a correção" />}
        </Notice>
    );
}

function CorrectForm({ f, ...props }: Props & { f: Correction }) {
    const ref = useRef<HTMLFormElement>(null);
    useFocusOnError(ref, f.form);
    const { data, setData, errors, processing } = f.form;
    return (
        <form
            ref={ref}
            onSubmit={f.submit}
            noValidate
            data-surface="solid"
            className="rounded-card border border-border bg-surface text-foreground shadow-elev-1"
        >
            <WhatItIs f={f}>
                <CaseLine legal_case={props.legal_case} />
            </WhatItIs>
            <CountsFrom f={f} courts={props.courts} />
            <Group title="Por que muda">
                <InternalOffsetField f={f} />
                <ReasonField
                    value={data.reason}
                    error={errors.reason}
                    hint="Fica no histórico do prazo, com a data anterior e a nova."
                    onChange={(reason) => setData('reason', reason)}
                />
            </Group>
            <div className="flex flex-wrap items-center justify-end gap-2 rounded-b-card border-t border-border bg-surface-subtle/60 px-5 py-4 sm:px-6">
                <Refusal form={f.form} />
                <Link href={deadlinePath(props.current.id)} className={buttonClasses('secondary')}>
                    Voltar sem salvar
                </Link>
                <Button type="submit" loading={processing}>
                    Salvar correção
                </Button>
            </div>
        </form>
    );
}

function Correcting(props: Props) {
    const f = useCorrection(props);
    return (
        <div className="space-y-5">
            <CurrentDate current={props.current} confirmed={f.confirmed} />
            <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1fr)_24rem] 2xl:grid-cols-[minmax(0,1fr)_28rem]">
                <CorrectForm f={f} {...props} />
                <PreviewPanel {...f.live} missing={f.missing} />
            </div>
        </div>
    );
}

export default function DeadlinesCorrect(props: Props) {
    const { firm, current, refusal } = props;
    return (
        <ErpLayout
            firmName={firm.name}
            title="Corrigir prazo"
            lead={<LeadLink href={deadlinePath(current.id)}>Voltar ao prazo</LeadLink>}
            description="Acerte os dados: a contagem é refeita e a anterior fica no histórico."
        >
            <Head title="Corrigir prazo — ActaZ" />
            {refusal ? (
                <Notice tone="warning" role="alert">
                    {refusal}
                </Notice>
            ) : (
                <Correcting {...props} />
            )}
        </ErpLayout>
    );
}
