import { financeOverviewText as text } from '../../../../i18n/financeOverview';
import { QuietEmpty } from '../../../dashboard/HomeRow';
import { cn, Section, SectionLink } from '../../../ui';
import { RANGES } from '../aging/clients';
import { isZero, money } from '../money';

/** Overdue receivables by age, with the colours of the delinquency page. */
export function Delinquency({ aging }: { aging: Record<string, string> }) {
    const ranges = RANGES.map((range) => ({ ...range, cents: aging[range.key] ?? '0' }));
    const clear = ranges.every(({ cents }) => isZero(cents));
    return (
        <Section
            title={text.aging}
            actions={!clear && <SectionLink href="/erp/financeiro/inadimplencia">{text.agingLink}</SectionLink>}
        >
            {clear ? (
                <QuietEmpty>{text.agingEmpty}</QuietEmpty>
            ) : (
                <dl className="divide-y divide-border text-sm">
                    {ranges.map(({ key, label, look, cents }) => (
                        <div key={key} className="flex items-center justify-between gap-3 py-2.5">
                            <dt className="flex items-center gap-2.5">
                                <span aria-hidden="true" className={cn('size-2.5 rounded-full', look)} />
                                {label}
                            </dt>
                            <dd className={cn('tabular-nums', isZero(cents) && 'text-foreground-muted')}>
                                {money(cents)}
                            </dd>
                        </div>
                    ))}
                </dl>
            )}
        </Section>
    );
}
