import { Link, router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { formatFinanceCents } from '../../../i18n/finance-money';
import { formatPpm, impostosPtBR as t, periodLabel, shortDate } from '../../../i18n/impostos';
import { closingText } from '../../../i18n/month-closing';
import {
    Button,
    buttonClasses,
    EmptyState,
    FormField,
    Input,
    Section,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { mutedText, Notice, SectionCard } from '../AdmUi';
import { useGuardedVisit } from '../useGuardedVisit';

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

export interface TaxCredits {
    irrf_cents: string;
    csll_cents?: string;
    csrf_cents: string;
    iss_cents: string;
}

export interface Computation {
    period: string;
    regime: string;
    basis: string;
    profile_revision: number;
    gross_revenue_cents: string;
    /** Services of the month, which CBS, IBS and ISS follow. Only in a month on the cash basis. */
    services_cents?: string;
    rbt12: { cents: string; source: string } | null;
    simples: {
        annex: string;
        bracket: number;
        nominal_ppm: number;
        effective_ppm: number;
    } | null;
    /** Revenue of the month above the limit of the Lucro Presumido. Absent when there is none. */
    presumption_increase?: {
        excess_cents: string;
        irpj_percent: number;
        csll_percent: number;
    };
    lines: TaxLine[];
    credits?: TaxCredits;
    estimated_cents: string;
    credits_applied_cents: string;
    net_due_cents: string;
    excess_credit_cents: string;
    warnings: string[];
    /** Why there is no estimate. Absent when there is one. */
    not_calculated?: string;
}

/** What a Simples Nacional firm had not received by the end of 2026. */
export interface Unreceived2026 {
    cents: string;
    cash_basis: boolean;
    das_due_on: string | null;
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

function CreditsBreakdown({
    credits,
    manual,
    notCalculated,
}: {
    credits?: TaxCredits;
    manual: boolean;
    notCalculated: boolean;
}) {
    if (!credits || notCalculated) return null;
    const csll = credits.csll_cents ?? '0';
    const hasAny =
        credits.irrf_cents !== '0' || csll !== '0' || credits.iss_cents !== '0' || credits.csrf_cents !== '0';
    if (!hasAny && !manual) return null;
    const labels = t.summary.creditsBreakdown;
    const parts = [
        `${labels.irrf}: ${money(credits.irrf_cents)}`,
        `${labels.csll}: ${money(csll)}`,
        `${labels.iss}: ${money(credits.iss_cents)}`,
    ];
    if (credits.csrf_cents !== '0') parts.push(`${labels.csrfLegacy}: ${money(credits.csrf_cents)}`);
    return (
        <p className="mt-3 text-sm text-foreground-muted tabular-nums">
            <span className="font-medium text-foreground">{labels.title}:</span> {parts.join(' · ')}
        </p>
    );
}

function increaseText(increase: NonNullable<Computation['presumption_increase']>) {
    return t.summary.presumptionIncrease
        .replace('{excess}', money(increase.excess_cents))
        .replace('{irpj}', String(increase.irpj_percent))
        .replace('{csll}', String(increase.csll_percent));
}

export function UnreceivedNotice({ unreceived }: { unreceived?: Unreceived2026 | null }) {
    if (!unreceived) return null;
    const total = unreceived.cents === '0' ? null : money(unreceived.cents);
    return (
        <Notice tone="warning">
            {t.unreceived2026(total, unreceived.cash_basis, shortDate(unreceived.das_due_on))}
        </Notice>
    );
}

type SummaryProps = {
    shown: Computation;
    /** The month has not ended, so money dated later is still forecast. */
    untilToday: boolean;
};

function Revenues({ shown, untilToday }: SummaryProps) {
    const received = money(shown.gross_revenue_cents);
    const partial = untilToday && shown.basis === 'caixa';
    if (!shown.services_cents) {
        return <SummaryItem label={partial ? t.summary.revenueUntilToday : t.summary.revenue} value={received} />;
    }
    return (
        <>
            <SummaryItem label={partial ? t.summary.receivedUntilToday : t.summary.received} value={received} />
            <SummaryItem label={t.summary.services} value={money(shown.services_cents)} />
        </>
    );
}

export function TaxSummary({ shown, untilToday }: SummaryProps) {
    const twoBases = shown.lines.some(isFixedIss) ? t.summary.twoBasesFixedIss : t.summary.twoBases;
    const notCalculated = Boolean(shown.not_calculated);
    const total = (cents: string) =>
        notCalculated || shown.lines.length === 0 ? t.summary.notCalculated : money(cents);
    return (
        <Section title="Resumo da estimativa">
            <dl className="grid gap-3 text-sm sm:grid-cols-2 lg:grid-cols-4">
                <Revenues shown={shown} untilToday={untilToday} />
                <SummaryItem label={t.summary.estimated} value={total(shown.estimated_cents)} />
                <SummaryItem label={t.summary.credits} value={total(shown.credits_applied_cents)} />
                <SummaryItem label={t.summary.net} value={total(shown.net_due_cents)} strong />
            </dl>
            {shown.services_cents && <p className="mt-3 text-sm text-foreground">{twoBases}</p>}
            <CreditsBreakdown
                credits={shown.credits}
                manual={shown.regime === 'lucro_real_manual'}
                notCalculated={notCalculated}
            />
            {shown.rbt12 && (
                <p className="mt-3 text-sm text-foreground-muted">
                    {t.summary.rbt12}: {money(shown.rbt12.cents)} ({t.summary.rbt12Source[shown.rbt12.source]})
                </p>
            )}
            {shown.simples && <p className="mt-1 text-sm text-foreground-muted">{simplesText(shown.simples)}</p>}
            {shown.presumption_increase && (
                <p className="mt-1 text-sm text-foreground-muted tabular-nums">
                    {increaseText(shown.presumption_increase)}
                </p>
            )}
            {shown.excess_credit_cents !== '0' && (
                <p className="mt-1 text-sm text-foreground-muted">
                    {t.summary.excess}: {money(shown.excess_credit_cents)}
                </p>
            )}
        </Section>
    );
}

/** The taxes that follow the services of the month whatever the basis of the firm is. */
const ON_SERVICES = ['cbs', 'ibs', 'iss'];

/** An ISS without a rate is an amount per professional: it follows neither the services nor the money. */
function isFixedIss({ tribute, rate_ppm: rate }: TaxLine) {
    return tribute === 'iss' && !rate;
}

function basisOf(line: TaxLine) {
    if (isFixedIss(line)) return t.lineBasis.fixed;
    return ON_SERVICES.includes(line.tribute) ? t.lineBasis.services : t.lineBasis.received;
}

function LineRow({ line, twoBases }: { line: TaxLine; twoBases: boolean }) {
    const num = 'text-right whitespace-nowrap tabular-nums';
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left font-medium">
                {t.tributes[line.tribute] ?? line.tribute}
                {twoBases && <span className="block text-xs font-normal text-foreground-muted">{basisOf(line)}</span>}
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

type TaxLinesProps = { lines: TaxLine[]; notCalculated: boolean; twoBases: boolean };

export function TaxLines({ lines, notCalculated, twoBases }: TaxLinesProps) {
    const right = ['base', 'rate', 'estimated', 'credit', 'net'] as const;
    return (
        <section aria-labelledby="tax-lines">
            <h2 id="tax-lines" className="sr-only">
                {t.table.tribute}
            </h2>
            {lines.length === 0 ? (
                <EmptyState title={notCalculated ? t.summary.notCalculated : t.emptyLines} />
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
                            <LineRow key={line.tribute} line={line} twoBases={twoBases} />
                        ))}
                    </TableBody>
                </Table>
            )}
        </section>
    );
}

export function ViewingNotice({ sequence, month }: { sequence: number; month: string }) {
    return (
        <Notice tone="info" role="status">
            {t.confirm.viewing.replace('{n}', String(sequence))}{' '}
            <Link className="ax-focus-ring rounded-control underline" href={`${TAX_PAGE}?month=${month}`}>
                {t.confirm.backToLive}
            </Link>
        </Notice>
    );
}

function ConfirmForm({ month, profileRevision, sha256 }: { month: string; profileRevision: number; sha256: string }) {
    const { submitting, run } = useGuardedVisit();
    const submit = (event: FormEvent) => {
        event.preventDefault();
        const data = {
            month,
            profile_revision: String(profileRevision),
            computed_sha256: sha256,
        };
        run((done) =>
            router.post(`${TAX_PAGE}/conferencias`, data, {
                preserveScroll: true,
                ...done,
            }),
        );
    };
    return (
        <form onSubmit={submit} className="space-y-2">
            <p className={mutedText}>{t.confirm.explain}</p>
            <Button type="submit" loading={submitting}>
                {t.confirm.submit}
            </Button>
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
    /** The live month has no estimate, so there is nothing to confirm or to compare. */
    notCalculated: boolean;
    monthClosed: boolean;
};

function ConfirmAction(p: ConfirmProps) {
    if (!p.canManage || p.viewingSnapshot) return null;
    if (p.monthClosed) return <p className={mutedText}>{closingText.confirmedByClosing}</p>;
    if (p.canConfirm && p.computedSha256 && p.profileRevision !== null) {
        return <ConfirmForm month={p.month} profileRevision={p.profileRevision} sha256={p.computedSha256} />;
    }
    return <p className={mutedText}>{p.notCalculated ? t.confirm.notCalculated : t.confirm.notEnded}</p>;
}

function confirmState(latest: Confirmation | null, p: ConfirmProps) {
    if (!latest) return t.confirm.none;
    if (p.notCalculated) return null;
    return latest.computed_sha256 === p.computedSha256 ? t.confirm.matches : t.confirm.differs;
}

export function ConfirmSection(p: ConfirmProps) {
    const state = confirmState(p.confirmations[0] ?? null, p);
    return (
        <SectionCard title={t.confirm.title}>
            {state && <p className="mb-2 text-sm text-foreground">{state}</p>}
            <ConfirmAction {...p} />
            {p.confirmations.length > 0 && <ConfirmationHistory confirmations={p.confirmations} />}
        </SectionCard>
    );
}

export function PeriodLine({ shown, regApIbsCbsSn }: { shown: Computation; regApIbsCbsSn?: string | null }) {
    const simplesOption =
        shown.regime === 'simples_nacional' && regApIbsCbsSn ? t.simplesRegime.options[regApIbsCbsSn] : undefined;
    return (
        <p className="text-sm text-foreground">
            {t.regime[shown.regime] ?? shown.regime} · {t.basis[shown.basis] ?? shown.basis} ·{' '}
            {periodLabel(shown.period)}
            {simplesOption ? ` · ${simplesOption}` : ''}
        </p>
    );
}
