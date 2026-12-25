import type { ReactNode } from 'react';

import { Avatar, cn, type Fact, Facts, Section } from '@/components/ui';

import { caseInstanceLabels, casePhaseLabels, clientPoloLabels, formatIsoDateBR, labelFor } from '../../../i18n/cases';
import { formatCurrencyBRL } from '../../../i18n/pt-BR';

/** The case fields shown on the dossier (`Cases/Show`). */
export interface CaseView {
    id: number;
    case_type: string;
    title: string;
    /** The title says so already; the other fields of the text are empty (#519). */
    has_unreadable_text?: boolean;
    status: string;
    case_number: string | null;
    court: string | null;
    court_unit: string | null;
    district: string | null;
    state: string | null;
    instance: string | null;
    phase: string | null;
    practice_area: string | null;
    client_polo: string | null;
    subject: string | null;
    opposing_party: string | null;
    cause_value_cents: number | null;
    opened_on: string | null;
    closed_on: string | null;
    description: string | null;
    outcome: string | null;
    outcome_at: string | null;
    outcome_amount: string | null;
    revision: number;
}

interface Props {
    legalCase: CaseView;
    areaLabels: Record<string, string>;
    responsibleName: string | null;
    /** How the case ended, under what is known about it. */
    children?: ReactNode;
}

type Group = { title: string; facts: (Fact | false)[]; columns?: 2 };

/** `null` when the field is empty, so `Facts` says once, at the end, what is not known. */
const known = (labels: Record<string, string>, value: string | null) => value && labelFor(labels, value);
const day = (date: string | null) => date && <span className="tabular-nums">{formatIsoDateBR(date)}</span>;

function courtFacts(c: CaseView): Group {
    return {
        title: 'Juízo',
        facts: [
            { label: 'Tribunal', value: c.court },
            { label: 'Vara / órgão julgador', value: c.court_unit },
            { label: 'Comarca / foro', value: [c.district, c.state].filter(Boolean).join(' / ') },
            { label: 'Instância', value: known(caseInstanceLabels, c.instance) },
            { label: 'Fase', value: known(casePhaseLabels, c.phase) },
        ],
        columns: 2,
    };
}

function causeFacts(c: CaseView, areaLabels: Record<string, string>): Group {
    const judicial = c.case_type === 'judicial';
    const value = c.cause_value_cents;
    return {
        title: judicial ? 'Causa' : 'Assunto',
        facts: [
            !judicial && { label: 'Assunto', value: c.subject },
            { label: 'Área de atuação', value: known(areaLabels, c.practice_area) },
            { label: 'Polo do cliente', value: known(clientPoloLabels, c.client_polo) },
            {
                label: judicial ? 'Valor da causa' : 'Valor envolvido',
                value: value === null ? null : <span className="tabular-nums">{formatCurrencyBRL(value)}</span>,
            },
        ],
    };
}

/** Without a closing date the case is simply still open, which is not a missing fact. */
function officeFacts(c: CaseView, responsibleName: string | null): Group {
    const responsible = responsibleName && (
        <span className="flex items-center gap-2">
            <Avatar name={responsibleName} />
            {responsibleName}
        </span>
    );
    return {
        title: 'Escritório',
        facts: [
            { label: 'Responsável', value: responsible },
            { label: 'Abertura', value: day(c.opened_on) },
            Boolean(c.closed_on) && { label: 'Encerramento', value: day(c.closed_on) },
        ],
    };
}

const BLOCK = 'mt-5 border-t border-border pt-4';

/** What is known about the case, in the three places people look for it. */
export default function CaseSummary({ legalCase: c, areaLabels, responsibleName, children }: Props) {
    const judicial = c.case_type === 'judicial';
    const groups = [...(judicial ? [courtFacts(c)] : []), causeFacts(c, areaLabels), officeFacts(c, responsibleName)];
    return (
        <Section title={judicial ? 'Dados do processo' : 'Dados do caso'} id="case-summary">
            <div className={cn('grid gap-x-8 gap-y-6 @2xl:grid-cols-2', judicial && '@3xl:grid-cols-4')}>
                {groups.map(({ title, facts, columns }) => (
                    <div key={title} className={cn('min-w-0', columns === 2 && 'col-span-full @3xl:col-span-2')}>
                        <h3 className="mb-3 border-b border-border pb-2 text-[0.8125rem] font-semibold text-foreground">
                            {title}
                        </h3>
                        <Facts items={facts} columns={columns ?? 1} />
                    </div>
                ))}
            </div>
            {c.description && (
                <div className={BLOCK}>
                    <h3 className="text-[0.8125rem] font-semibold text-foreground">Observações</h3>
                    <p className="mt-1.5 max-w-[75ch] text-sm leading-relaxed whitespace-pre-line text-foreground">
                        {c.description}
                    </p>
                </div>
            )}
            {children && <div className={BLOCK}>{children}</div>}
        </Section>
    );
}
