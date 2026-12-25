import { Link } from '@inertiajs/react';

import { cn, Facts, Section } from '../../ui';
import { CalculationWarnings, TrailLines } from '../CalculationTrail';
import { type Calculation, formatPlainDateBR } from '../calculation';
import { KIND_LABEL } from '../DeadlineList';
import { linkClass } from '../surface';
import type { DeadlineDetail } from './types';

const NATURE_LABEL: Record<string, string> = {
    judicial: 'judicial (ajuizamento)',
    extrajudicial: 'extrajudicial',
};

function kindOf({ kind, substantive_nature }: DeadlineDetail): string {
    const label = KIND_LABEL[kind] ?? kind;
    return substantive_nature ? `${label} — ${NATURE_LABEL[substantive_nature]}` : label;
}

const DAYS: Record<string, [one: string, many: string]> = {
    procedural: ['dia útil', 'dias úteis'],
    criminal: ['dia corrido', 'dias corridos'],
};

const setByHand = (calculation: Calculation) => calculation.warnings.some(({ code }) => code === 'date_set_by_hand');

/**
 * Civil procedure counts business days (art. 219 CPC) and criminal procedure calendar days (art. 798 CPP); the trail words the length of a substantive one. A date
 * set by hand has no length of its own.
 */
function lengthOf({ kind, calculation }: DeadlineDetail): string | undefined {
    if (!calculation || !(kind in DAYS) || setByHand(calculation)) return undefined;
    const length = calculation.effective_length;
    const [one, many] = DAYS[kind];
    return length === 1 ? `1 ${one}` : `${length} ${many}`;
}

/** Under the page's title: the case it belongs to. */
export function DeadlineContext({ deadline }: { deadline: DeadlineDetail }) {
    const { case_number, case_title } = deadline;
    return (
        <p className="min-w-0">
            <Link
                href={`/erp/juridico/cases/${deadline.legal_case_id}`}
                className={cn(linkClass, case_number && 'mr-1 font-mono text-[0.8125rem] whitespace-nowrap')}
            >
                {case_number ?? case_title}
            </Link>{' '}
            {case_number && case_title}
        </p>
    );
}

function BigDay({ date, mark }: { date: string; mark: string }) {
    return (
        <span className="mt-0.5 flex items-center gap-2.5 text-2xl leading-tight font-semibold tracking-tight tabular-nums sm:text-[1.75rem]">
            <span aria-hidden="true" className={cn('h-7 w-1 shrink-0 rounded-full', mark)} />
            {formatPlainDateBR(date)}
        </span>
    );
}

/** The two dates that rule the work, then what they were counted from. */
export function DeadlineDates({ deadline }: { deadline: DeadlineDetail }) {
    const published = deadline.calculation?.publication_date;
    return (
        <Section title="Datas">
            <Facts
                missing={false}
                items={[
                    { label: 'Prazo fatal', value: <BigDay date={deadline.fatal_deadline} mark="bg-danger" /> },
                    { label: 'Prazo interno', value: <BigDay date={deadline.soft_deadline} mark="bg-warning" /> },
                ]}
            />
            <Facts
                columns={3}
                missing={false}
                className="mt-5 border-t border-border pt-4"
                items={[
                    { label: 'Tipo', value: kindOf(deadline) },
                    { label: 'Publicação', value: published && formatPlainDateBR(published) },
                    { label: 'Duração efetiva', value: lengthOf(deadline) },
                ]}
            />
        </Section>
    );
}

export function DeadlineCalculation({ calculation }: { calculation: Calculation }) {
    return (
        <Section title="Memória de cálculo">
            <div className="space-y-5">
                <CalculationWarnings warnings={calculation.warnings} />
                <TrailLines calculation={calculation} />
            </div>
        </Section>
    );
}
