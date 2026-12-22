import { Link } from '@inertiajs/react';
import { useMemo } from 'react';

import { financeOverviewText as text } from '../../../../i18n/financeOverview';
import { QuietEmpty } from '../../../dashboard/HomeRow';
import { buttonClasses, Section, SectionLink } from '../../../ui';
import { type Flow, flowOf } from '../cash-flow/flow';
import { FlowChart, Legend } from '../cash-flow/FlowChart';
import { LowBalance } from '../cash-flow/FlowHead';
import { addDays } from '../dates';
import { isZero, money } from '../money';
import type { OverviewPage } from './types';

const LINK = 'ax-focus-ring rounded-control underline decoration-border-strong underline-offset-4';

type LateProps = Pick<OverviewPage, 'today' | 'receivable' | 'payable'> & { overdue: Flow['overdue']; from: string };

/** The forecast counts only the late titles of its period, so say which and open exactly those. */
function LateNote({ overdue, from, today, receivable, payable }: LateProps) {
    if (isZero(receivable.overdue_cents) && isZero(payable.overdue_cents)) return null;
    const sides = [
        { kind: 'receber', cents: overdue?.projectedIn ?? '0', all: receivable.overdue_cents },
        { kind: 'pagar', cents: overdue?.projectedOut ?? '0', all: payable.overdue_cents },
    ];
    const counted = sides.filter(({ cents }) => !isZero(cents));
    const older = sides.some(({ cents, all }) => BigInt(all) > BigInt(cents));
    const period = `due_from=${from}&due_until=${addDays(today, -1)}`;
    if (counted.length === 0) return <p className="mt-3 text-xs text-foreground-muted">{text.lateNone}</p>;
    return (
        <p className="mt-3 text-xs text-foreground-muted">
            {text.lateCounted}{' '}
            {counted.map(({ kind, cents }, index) => (
                <span key={kind}>
                    {index > 0 && ' e '}
                    <Link href={`/erp/financeiro/titulos?kind=${kind}&${period}`} className={LINK}>
                        {money(cents)} a {kind}
                    </Link>
                </span>
            ))}
            .{older && ` ${text.lateOlder}`}
        </p>
    );
}

/** The cash flow's chart over its default period: whether the money lasts is a trend, not a number. */
export function Forecast({ flow: { rows, filters }, today, receivable, payable }: OverviewPage) {
    const flow = useMemo(() => flowOf({ rows, filters }, today), [rows, filters, today]);
    const link = <SectionLink href="/erp/financeiro/fluxo-de-caixa">{text.forecastLink}</SectionLink>;
    const action = (
        <Link href="/erp/financeiro/titulos" className={buttonClasses('secondary')}>
            {text.forecastAction}
        </Link>
    );
    return (
        <>
            <LowBalance flow={flow} grouping={filters.grouping} />
            <Section title={text.forecast} actions={link}>
                {flow.balanceToday === null ? (
                    <QuietEmpty action={action}>{text.forecastEmpty}</QuietEmpty>
                ) : (
                    <>
                        <div className="mb-3 flex justify-end">
                            <Legend />
                        </div>
                        <FlowChart flow={flow} grouping={filters.grouping} now={today} />
                        <LateNote
                            overdue={flow.overdue}
                            from={filters.from}
                            today={today}
                            receivable={receivable}
                            payable={payable}
                        />
                    </>
                )}
            </Section>
        </>
    );
}
