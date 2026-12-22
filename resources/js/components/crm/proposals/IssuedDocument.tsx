import type { ReactNode } from 'react';

import { issuedText as text, termsText } from '../../../i18n/proposals';
import { cn } from '../../ui';
import { clauseRows, type DocumentProps, feeRows, partyRows, type Row, serviceRows, totalRow } from './document-rows';

function Part({ title, children }: { title: string; children: ReactNode }) {
    return (
        <section className="grid gap-x-8 gap-y-3 px-6 py-5 md:grid-cols-[11rem_minmax(0,1fr)]">
            <h2 className="text-sm font-semibold">{title}</h2>
            {children}
        </section>
    );
}

/** The paper names the unit; here the value already shows it. */
const withoutUnit = (label: string) => label.replace(/ \((?:R\$|%)\)$/, '');

/** Short answers side by side; clauses are read one under the other. */
function Rows({ rows, wide = false }: { rows: Row[]; wide?: boolean }) {
    return (
        <dl className={cn('grid gap-x-6 gap-y-4', !wide && 'sm:grid-cols-2')}>
            {rows.map(([label, value]) =>
                value === null || value === '' ? null : (
                    <div key={label} className="min-w-0">
                        <dt className="text-[0.8125rem] text-foreground-muted">{withoutUnit(label)}</dt>
                        <dd className="mt-0.5 text-sm leading-relaxed [overflow-wrap:anywhere] whitespace-pre-wrap">
                            {value}
                        </dd>
                    </div>
                ),
            )}
        </dl>
    );
}

/** What was issued, to be read on the screen. The printed page has its own look. */
export function IssuedDocument(props: DocumentProps) {
    const [label, total] = totalRow(props);
    return (
        <article
            data-surface="solid"
            className="min-w-0 divide-y divide-border rounded-card border border-border bg-surface text-foreground shadow-elev-1"
        >
            <Part title={text.parties}>
                <Rows rows={partyRows(props, '\n')} />
            </Part>
            <Part title={termsText.objectTitle}>
                <Rows wide rows={serviceRows(props)} />
            </Part>
            <Part title={termsText.feesTitle}>
                <div className="space-y-4">
                    {total !== null && (
                        <div>
                            <p className="text-[0.8125rem] text-foreground-muted">{label}</p>
                            <p className="mt-1 text-2xl leading-tight font-semibold tabular-nums">{total}</p>
                        </div>
                    )}
                    <Rows rows={feeRows(props)} />
                </div>
            </Part>
            <Part title={text.conditions}>
                <Rows wide rows={clauseRows(props)} />
            </Part>
        </article>
    );
}
