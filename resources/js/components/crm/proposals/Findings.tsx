import type { ReactNode } from 'react';

import { reviewText as text } from '../../../i18n/proposals';
import { canAnimate, Lively, Reveal, Swap } from '../../motion';
import { cn } from '../../ui';
import { CrmIcon } from '../icons';
import type { Finding } from './types';

/** Where each rule is answered, by its code in the server. */
const FIELDS: Record<string, string> = {
    object: 'terms-object',
    scope: 'terms-scope',
    payment: 'terms-payment',
    expenses: 'terms-expenses',
    court_costs: 'terms-court-costs',
    settlement: 'terms-settlement',
    sucumbencia: 'terms-sucumbencia',
    adjustment_termination: 'terms-adjustment',
    validity_days: 'terms-validity',
    fee_mode: 'terms-mode',
    fee_values: 'terms-mode',
    fee_zero: 'terms-fixed',
    pro_bono_paid: 'terms-pro-bono',
    success_in_money: 'terms-money',
    sucumbencia_estimate: 'terms-sucumbencia-estimate',
    quota_litis_limit: 'terms-percentage',
    minimum_invalid: 'terms-service',
};

function goToField(id: string) {
    const place = document.getElementById(id);
    const control = place?.matches('fieldset') ? place.querySelector('input') : place;
    control?.focus({ preventScroll: true });
    place?.scrollIntoView?.({ block: 'center', behavior: canAnimate() ? 'smooth' : 'auto' });
}

type GroupProps = { title: string; tone: 'danger' | 'warning'; children: ReactNode };

/** One kind of finding, under a line that says how many there are and what is expected. */
function Group({ title, tone, children }: GroupProps) {
    const isDanger = tone === 'danger';
    return (
        <Reveal>
            <h3 className="mb-1 flex items-center gap-2 text-sm font-semibold">
                <CrmIcon
                    name={isDanger ? 'stop' : 'warn'}
                    className={cn('size-4 shrink-0', isDanger ? 'text-danger' : 'text-warning')}
                />
                <Swap value={title}>{title}</Swap>
            </h3>
            {children}
        </Reveal>
    );
}

function Block({ finding }: { finding: Finding }) {
    const field = FIELDS[finding.code];
    if (!field) return <p className="px-2 py-1.5">{finding.message}</p>;
    return (
        <button
            type="button"
            onClick={() => goToField(field)}
            className="group ax-focus-ring flex w-full cursor-pointer items-start justify-between gap-2 rounded-control px-2 py-1.5 text-left hover:bg-surface-subtle"
        >
            <span>
                {finding.message}
                <span className="sr-only"> {text.goTo}</span>
            </span>
            <CrmIcon
                name="go"
                className="mt-0.5 size-4 shrink-0 text-foreground-muted transition-transform group-hover:translate-x-0.5"
            />
        </button>
    );
}

/** What stops the proposal. Most of it rests on the same articles, which are named once. */
export function Blocks({ findings }: { findings: Finding[] }) {
    if (findings.length === 0) return null;
    const articles = [...new Set(findings.flatMap(({ citation }) => citation.split('; ')))];
    return (
        <Group tone="danger" title={text.toSolve(findings.length)}>
            <Lively className="relative ml-4">
                {findings.map((finding) => (
                    <li key={finding.code} className="list-none text-sm">
                        <Block finding={finding} />
                    </li>
                ))}
            </Lively>
            <p className="mt-1.5 ml-6 text-xs text-foreground-muted">{articles.join('; ')}</p>
        </Group>
    );
}

type WarningsProps = {
    title: string;
    findings: Finding[];
    /** How the person answers one of them. */
    answer?: (finding: Finding) => ReactNode;
};

/** What the lawyer has to weigh, each with the article it comes from. */
export function Warnings({ title, findings, answer }: WarningsProps) {
    if (findings.length === 0) return null;
    return (
        <Group tone="warning" title={title}>
            <Lively className="relative ml-6 space-y-3">
                {findings.map((finding) => (
                    <li key={finding.code} className="list-none text-sm">
                        <p>{finding.message}</p>
                        <p className="mt-0.5 text-xs text-foreground-muted">{finding.citation}</p>
                        {answer && <div className="mt-2">{answer(finding)}</div>}
                    </li>
                ))}
            </Lively>
        </Group>
    );
}
