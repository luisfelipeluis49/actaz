import { Head, Link } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money';
import { Button, Card } from '../../../components/ui';
import { MonthRangeFields } from '../../../components/finance/part-a/MonthRangeFields';
import { MutedText, Notice, PageHeader } from '../../../components/finance/part-a/shared';
import {
    CashBookSection,
    PeriodTable,
    ThirdPartySection,
    WithholdingSection,
    WithholdingTotalsSection,
} from '../../../components/finance/part-a/books/BooksTables';
import { autonomoDirection, type Report } from '../../../components/finance/part-a/books/types';

type Props = { firm: { name: string }; from: string; until: string; report: Report; legal_note: string };
const cents = formatFinanceCents;
const navLink =
    'ax-focus-ring rounded-control text-foreground underline underline-offset-4 hover:text-foreground-muted';

function validate(event: FormEvent<HTMLFormElement>) {
    const form = event.currentTarget;
    const start = (form.elements.namedItem('from') as HTMLInputElement).value;
    const untilField = form.elements.namedItem('until') as HTMLInputElement;
    const end = untilField.value;
    if (start > end) {
        event.preventDefault();
        untilField.setCustomValidity('O mês final deve ser igual ou posterior ao inicial.');
        untilField.reportValidity();
    } else {
        (event.currentTarget.elements.namedItem('until') as HTMLInputElement).setCustomValidity('');
    }
}

function BooksNav({ from, until }: { from: string; until: string }) {
    return (
        <nav aria-label="Relatórios financeiros" className="flex flex-wrap gap-3 text-sm font-medium">
            <Link
                className={navLink}
                href={`/erp/financeiro/livro-caixa?from=${encodeURIComponent(from)}&until=${encodeURIComponent(until)}`}
            >
                Livro-Caixa
            </Link>
            <Link className={navLink} href="/erp/financeiro/orcamento">
                Orçamento e realizado
            </Link>
            <Link className={navLink} href="/erp/financeiro/exportacao">
                Exportação contábil
            </Link>
            <Link className={navLink} href="/erp/financeiro/retencao">
                Retenção documental
            </Link>
        </nav>
    );
}

function BooksFilters({ from, until }: { from: string; until: string }) {
    return (
        <Card className="p-4">
            <form
                action="/erp/financeiro/livros-e-relatorios"
                method="get"
                onSubmit={validate}
                className="flex flex-wrap items-end gap-4"
            >
                <MonthRangeFields prefix="books" from={from} until={until} fromLabel="De" untilLabel="Até" />
                <Button type="submit">Aplicar período</Button>
            </form>
        </Card>
    );
}

function AutonomoSection({ report }: { report: Report }) {
    const toBasis = (rows: Report['autonomo']) =>
        rows.map((row) => ({ month: row.month, direction: autonomoDirection(row), total_cents: row.total_cents }));
    return (
        <>
            <Notice tone="warning" role="note">
                <h2 className="font-semibold">Carnê-Leão — base de caixa</h2>
                <p className="mt-1">
                    Somente despesas indispensáveis à atividade podem ser dedutíveis. Despesas pessoais ficam fora deste
                    livro e aparecem apenas na visão de gestão.
                </p>
            </Notice>
            <PeriodTable
                title="Livro-Caixa mensal — recebimentos PF/PJ e despesas dedutíveis"
                rows={toBasis(report.autonomo)}
            />
            <PeriodTable title="Resumo anual do Carnê-Leão" rows={toBasis(report.autonomo_year_summary)} />
        </>
    );
}

function BooksHeader({
    from,
    until,
    report,
    legalNote,
}: {
    from: string;
    until: string;
    report: Report;
    legalNote: string;
}) {
    return (
        <PageHeader title="Livros e relatórios">
            <p className="text-sm text-foreground-muted">
                Base fiscal ativa em todos os relatórios:{' '}
                <strong className="text-foreground">{report.recognition === 'caixa' ? 'caixa' : 'competência'}.</strong>
            </p>
            <p className="text-sm text-foreground-muted">{legalNote}</p>
            <div className="pt-1">
                <BooksNav from={from} until={until} />
            </div>
        </PageHeader>
    );
}

export default function FinanceBooks({ firm, from, until, report, legal_note }: Props) {
    const autonomo = report.legal_form === 'autonomo_pf';
    return (
        <ErpLayout firmName={firm.name} title="Livros e relatórios" compact>
            <Head title="Livros e relatórios · ActaZ" />
            <main className="mx-auto max-w-6xl space-y-7">
                <BooksHeader from={from} until={until} report={report} legalNote={legal_note} />
                <BooksFilters from={from} until={until} />
                <CashBookSection rows={report.cash_book} />
                {!autonomo && (
                    <>
                        <PeriodTable title="Receitas e despesas — caixa" rows={report.cash_basis} />
                        <PeriodTable title="Receitas e despesas — competência" rows={report.accrual_basis} />
                    </>
                )}
                <WithholdingSection rows={report.withholding} />
                <WithholdingTotalsSection rows={report.withholding_totals} />
                {autonomo && <AutonomoSection report={report} />}
                <ThirdPartySection rows={report.third_party_subledger} />
                {autonomo && (
                    <MutedText>
                        Despesas pessoais na visão de gestão: {cents(report.personal_expenses_cents)}. Não integram o
                        Livro-Caixa.
                    </MutedText>
                )}
            </main>
        </ErpLayout>
    );
}
