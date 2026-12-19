import { Link, router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { formatFinanceCents } from '../../../i18n/finance-money';
import { formatPpm, impostosPtBR as t, periodLabel, shortDate } from '../../../i18n/impostos';
import {
    Button,
    buttonClasses,
    FormField,
    Input,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { mutedText, Notice, SectionCard } from '../AdmUi';

/** Monthly tax estimate on /erp/adm/impostos: summary, per-tribute lines and confirmations. */

export interface TaxLine {
    tribute: string;
    base_cents: string;
    rate_ppm: number;
    estimated_cents: string;
    credit_cents: string;
    net_due_cents: string;
    excess_credit_cents: string;
    due_on: string | null;
}

export interface Computation {
    period: string;
    regime: string;
    basis: string;
    profile_revision: number;
    gross_revenue_cents: string;
    rbt12: { cents: string; source: string } | null;
    simples: { annex: string; bracket: number; nominal_ppm: number; effective_ppm: number } | null;
    lines: TaxLine[];
    credits: { irrf_cents: string; csrf_cents: string; iss_cents: string };
    estimated_cents: string;
    credits_applied_cents: string;
    net_due_cents: string;
    excess_credit_cents: string;
    warnings: string[];
}

export interface Confirmation {
    id: number;
    sequence: number;
    period: string;
    computed_sha256: string;
    net_due_cents: string;
    confirmed_by: string | null;
    confirmed_at: string;
}

export const TAX_PAGE = '/erp/adm/impostos';
const money = (cents: string) => formatFinanceCents(cents);

export function MonthPicker({ month }: { month: string }) {
    const [value, setValue] = useState(month);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        router.get(TAX_PAGE, { month: value });
    };
    return (
        <form onSubmit={submit} className="flex items-end gap-2">
            <FormField id="tax-month" label={t.month} required>
                <Input type="month" value={value} onChange={(event) => setValue(event.target.value)} />
            </FormField>
            <Button type="submit" variant="secondary">
                {t.show}
            </Button>
        </form>
    );
}

function SummaryItem({ label, value, strong = false }: { label: string; value: string; strong?: boolean }) {
    return (
        <div>
            <dt className="text-foreground-muted">{label}</dt>
            <dd
                className={
                    strong
                        ? 'font-serif text-2xl text-foreground tabular-nums'
                        : 'text-base font-medium text-foreground tabular-nums'
                }
            >
                {value}
            </dd>
        </div>
    );
}

function simplesText(simples: NonNullable<Computation['simples']>) {
    return t.summary.simples
        .replace('{bracket}', String(simples.bracket))
        .replace('{annex}', simples.annex)
        .replace('{nominal}', formatPpm(simples.nominal_ppm))
        .replace('{effective}', formatPpm(simples.effective_ppm));
}

export function TaxSummary({ shown }: { shown: Computation }) {
    return (
        <section
            aria-labelledby="tax-summary"
            className="mb-6 rounded-card border border-border bg-surface p-4 shadow-elev-1"
        >
            <h2 id="tax-summary" className="sr-only">
                {t.pageTitle}
            </h2>
            <dl className="grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-4">
                <SummaryItem label={t.summary.revenue} value={money(shown.gross_revenue_cents)} />
                <SummaryItem label={t.summary.estimated} value={money(shown.estimated_cents)} />
                <SummaryItem label={t.summary.credits} value={money(shown.credits_applied_cents)} />
                <SummaryItem label={t.summary.net} value={money(shown.net_due_cents)} strong />
            </dl>
            {shown.rbt12 && (
                <p className="mt-3 text-sm text-foreground-muted">
                    {t.summary.rbt12}: {money(shown.rbt12.cents)} ({t.summary.rbt12Source[shown.rbt12.source]})
                </p>
            )}
            {shown.simples && <p className="mt-1 text-sm text-foreground-muted">{simplesText(shown.simples)}</p>}
            {shown.excess_credit_cents !== '0' && (
                <p className="mt-1 text-sm text-foreground-muted">
                    {t.summary.excess}: {money(shown.excess_credit_cents)}
                </p>
            )}
        </section>
    );
}

function LineRow({ line }: { line: TaxLine }) {
    const num = 'text-right whitespace-nowrap tabular-nums';
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left font-medium">
                {t.tributes[line.tribute] ?? line.tribute}
            </th>
            <TableCell className={num}>{money(line.base_cents)}</TableCell>
            <TableCell className={num}>{line.rate_ppm ? formatPpm(line.rate_ppm) : '—'}</TableCell>
            <TableCell className={num}>{money(line.estimated_cents)}</TableCell>
            <TableCell className={num}>{money(line.credit_cents)}</TableCell>
            <TableCell className={`${num} font-semibold`}>{money(line.net_due_cents)}</TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">{shortDate(line.due_on)}</TableCell>
        </TableRow>
    );
}

export function TaxLines({ lines }: { lines: TaxLine[] }) {
    const right = ['base', 'rate', 'estimated', 'credit', 'net'] as const;
    return (
        <section aria-labelledby="tax-lines" className="mb-6">
            <h2 id="tax-lines" className="sr-only">
                {t.table.tribute}
            </h2>
            {lines.length === 0 ? (
                <p className="rounded-card border border-border bg-surface px-4 py-6 text-sm text-foreground-muted">
                    {t.emptyLines}
                </p>
            ) : (
                <Table caption={t.table.tribute} captionHidden>
                    <TableHead>
                        <tr>
                            <TableHeaderCell>{t.table.tribute}</TableHeaderCell>
                            {right.map((key) => (
                                <TableHeaderCell key={key} className="text-right">
                                    {t.table[key]}
                                </TableHeaderCell>
                            ))}
                            <TableHeaderCell>{t.table.due}</TableHeaderCell>
                        </tr>
                    </TableHead>
                    <TableBody>
                        {lines.map((line) => (
                            <LineRow key={line.tribute} line={line} />
                        ))}
                    </TableBody>
                </Table>
            )}
        </section>
    );
}

export function ViewingNotice({ sequence, month }: { sequence: number; month: string }) {
    return (
        <Notice tone="info" role="status" className="mb-4">
            {t.confirm.viewing.replace('{n}', String(sequence))}{' '}
            <Link className="ax-focus-ring rounded-control underline" href={`${TAX_PAGE}?month=${month}`}>
                {t.confirm.backToLive}
            </Link>
        </Notice>
    );
}

function ConfirmForm({ month, profileRevision, sha256 }: { month: string; profileRevision: number; sha256: string }) {
    const submit = (event: FormEvent) => {
        event.preventDefault();
        router.post(
            `${TAX_PAGE}/conferencias`,
            { month, profile_revision: String(profileRevision), computed_sha256: sha256 },
            { preserveScroll: true },
        );
    };
    return (
        <form onSubmit={submit} className="space-y-2">
            <p className={mutedText}>{t.confirm.explain}</p>
            <Button type="submit">{t.confirm.submit}</Button>
        </form>
    );
}

function ConfirmationHistory({ confirmations }: { confirmations: Confirmation[] }) {
    return (
        <div className="mt-4">
            <h3 className="mb-1 text-sm font-semibold text-foreground">{t.confirm.history}</h3>
            <ul className="divide-y divide-border text-sm">
                {confirmations.map((row) => (
                    <li key={row.id} className="flex flex-wrap items-center justify-between gap-2 py-2">
                        <span className="text-foreground">
                            {t.confirm.entry
                                .replace('{n}', String(row.sequence))
                                .replace('{by}', row.confirmed_by ?? '—')
                                .replace('{at}', row.confirmed_at)}{' '}
                            · {money(row.net_due_cents)}
                        </span>
                        <Link className={buttonClasses('secondary', 'sm')} href={`${TAX_PAGE}?conferencia=${row.id}`}>
                            {t.confirm.open}
                        </Link>
                    </li>
                ))}
            </ul>
        </div>
    );
}

export type ConfirmProps = {
    month: string;
    confirmations: Confirmation[];
    computedSha256: string | null;
    profileRevision: number | null;
    viewingSnapshot: boolean;
    canManage: boolean;
    canConfirm: boolean;
};

function ConfirmAction(p: ConfirmProps) {
    if (!p.canManage || p.viewingSnapshot) return null;
    if (p.canConfirm && p.computedSha256 && p.profileRevision !== null) {
        return <ConfirmForm month={p.month} profileRevision={p.profileRevision} sha256={p.computedSha256} />;
    }
    return <p className={mutedText}>{t.confirm.notEnded}</p>;
}

export function ConfirmSection(p: ConfirmProps) {
    const latest = p.confirmations[0] ?? null;
    const state = latest
        ? latest.computed_sha256 === p.computedSha256
            ? t.confirm.matches
            : t.confirm.differs
        : t.confirm.none;
    return (
        <SectionCard title={t.confirm.title}>
            <p className="mb-2 text-sm text-foreground">{state}</p>
            <ConfirmAction {...p} />
            {p.confirmations.length > 0 && <ConfirmationHistory confirmations={p.confirmations} />}
        </SectionCard>
    );
}

export function PeriodLine({ shown }: { shown: Computation }) {
    return (
        <p className="mb-3 text-sm text-foreground">
            {t.regime[shown.regime] ?? shown.regime} · {t.basis[shown.basis] ?? shown.basis} ·{' '}
            {periodLabel(shown.period)}
        </p>
    );
}
