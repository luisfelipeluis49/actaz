import { Link } from '@inertiajs/react';
import { useMemo } from 'react';

import { financeOverviewText as text } from '../../../../i18n/financeOverview';
import { QuietEmpty } from '../../../dashboard/HomeRow';
import { buttonClasses, Section, SectionLink } from '../../../ui';
import { type Flow, flowOf } from '../cash-flow/flow';
import { FlowChart, Legend } from '../cash-flow/FlowChart';
import { LowBalance } from '../cash-flow/FlowHead';
import { isZero, money } from '../money';
import type { OverviewPage } from './types';

const LINK = 'ax-focus-ring rounded-control underline decoration-border-strong underline-offset-4';

type LateProps = Pick<OverviewPage, 'receivable' | 'payable'> & { overdue: Flow['overdue']; from: string };

/** The forecast counts only the late titles of its period, so say which and open those. */
function LateNote({ overdue, from, receivable, payable }: LateProps) {
    const counted = [
        { kind: 'receber', cents: overdue?.projectedIn ?? '0' },
        { kind: 'pagar', cents: overdue?.projectedOut ?? '0' },
    ].filter(({ cents }) => !isZero(cents));
    const older = receivable.older_count + payable.older_count > 0;
    if (counted.length === 0) {
        return older ? <p className="mt-3 text-xs text-foreground-muted">{text.lateNone}</p> : null;
    }
    return (
        <p className="mt-3 text-xs text-foreground-muted">
            {text.lateCounted}{' '}
            {counted.map(({ kind, cents }, index) => (
                <span key={kind}>
                    {index > 0 && text.lateAnd}
                    <Link
                        href={`/erp/financeiro/titulos?kind=${kind}&overdue=true&due_from=${from}&forecast=true`}
                        className={LINK}
                    >
                        {text.lateSide(money(cents), kind)}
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
                {flow.startingBalance === null ? (
                    <QuietEmpty action={action}>{text.forecastEmpty}</QuietEmpty>
                ) : (
                    <>
                        <div className="mb-3 flex justify-end">
                            <Legend />
                        </div>
                        <FlowChart flow={flow} grouping={filters.grouping} now={today} />
                    </>
                )}
                {/* A period with no rows can still have late titles from before it. */}
                <LateNote overdue={flow.overdue} from={filters.from} receivable={receivable} payable={payable} />
            </Section>
        </>
    );
}
