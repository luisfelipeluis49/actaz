import { Head, Link } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money';

type BasisRow = { month: string; direction: string; total_cents: string };
type Withholding = {
    month: string;
    payer: string;
    payer_id: number;
    payer_document_masked: string;
    invoice_number: string;
    irrf_cents: string;
    csrf_cents: string;
    iss_cents: string;
    total_cents: string;
};
type WithholdingTotal = {
    month: string;
    payer: string;
    payer_id: number;
    payer_document_masked: string;
    total_cents: string;
};
type Autonomo = { month: string; payer_type: string; direction: string; total_cents: string };
type Book = { category_code: string; category_name: string; direction: string; total_cents: string };
type ThirdPartySubledgerRow = {
    client_name: string;
    case_reference: string | null;
    receipt_count: number;
    balance_cents: string;
};
type Report = {
    legal_form: string;
    recognition: string;
    cash_book: Book[];
    cash_basis: BasisRow[];
    accrual_basis: BasisRow[];
    withholding: Withholding[];
    withholding_totals: WithholdingTotal[];
    autonomo: Autonomo[];
    autonomo_year_summary: Autonomo[];
    personal_expenses_cents: string;
    third_party_subledger: ThirdPartySubledgerRow[];
};
type Props = { firm: { name: string }; from: string; until: string; report: Report; legal_note: string };
const cents = formatFinanceCents;
const table = 'min-w-[680px] w-full text-left text-sm';
const monthName = (month: string) => {
    if (/^\d{4}$/.test(month)) return month;
    const date = new Date(`${month}-01T12:00:00`);
    return new Intl.DateTimeFormat('pt-BR', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(date);
};

function autonomoDirection(row: Autonomo) {
    if (row.payer_type === '—') {
        return row.direction === 'entrada' ? 'Reversão de despesa dedutível' : 'Despesa dedutível';
    }
    return row.direction === 'entrada' ? `Recebimento ${row.payer_type}` : `Estorno de recebimento ${row.payer_type}`;
}

function PeriodTable({ title, rows }: { title: string; rows: BasisRow[] }) {
    const headingId = `period-${title
        .normalize('NFD')
        .replace(/[\u0300-\u036f]/g, '')
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')}-heading`;
    return (
        <section aria-labelledby={headingId} className="space-y-3">
            <h2 id={headingId} className="text-xl font-semibold">
                {title}
            </h2>
            <div
                tabIndex={0}
                role="region"
                aria-label={title}
                className="max-w-full overflow-x-auto rounded-lg border border-slate-200"
            >
                <table className={table}>
                    <caption className="p-3 text-left">
                        Valores consolidados por mês e direção, em centavos de BRL.
                    </caption>
                    <thead className="bg-slate-100">
                        <tr>
                            <th scope="col" className="p-3">
                                Mês
                            </th>
                            <th scope="col" className="p-3">
                                Direção
                            </th>
                            <th scope="col" className="p-3">
                                Total
                            </th>
                        </tr>
                    </thead>
                    <tbody>
                        {rows.map((row) => (
                            <tr key={`${row.month}:${row.direction}`} className="border-t">
                                <th scope="row" className="p-3 font-medium">
                                    {monthName(row.month)}
                                </th>
                                <td className="p-3">
                                    {row.direction === 'entrada'
                                        ? 'Recebimentos'
                                        : row.direction === 'saida'
                                          ? 'Despesas'
                                          : row.direction}
                                </td>
                                <td className="p-3 tabular-nums">{cents(row.total_cents)}</td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>
            {rows.length === 0 && <p className="text-sm text-slate-600">Nenhum movimento no período.</p>}
        </section>
    );
}

export default function FinanceBooks({ firm, from, until, report, legal_note }: Props) {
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
    return (
        <ErpLayout firmName={firm.name} title="Livros e relatórios" compact>
            <Head title="Livros e relatórios · ActaZ" />
            <main className="mx-auto max-w-6xl space-y-7">
                <header className="space-y-2">
                    <h1 className="text-2xl font-semibold">Livros e relatórios</h1>
                    <p className="text-sm text-slate-700">
                        Base fiscal ativa em todos os relatórios:{' '}
                        <strong>{report.recognition === 'caixa' ? 'caixa' : 'competência'}.</strong>
                    </p>
                    <p className="text-sm text-slate-700">{legal_note}</p>
                    <nav
                        aria-label="Relatórios financeiros"
                        className="flex flex-wrap gap-3 text-sm font-medium underline"
                    >
                        <Link
                            href={`/erp/financeiro/livro-caixa?from=${encodeURIComponent(from)}&until=${encodeURIComponent(until)}`}
                        >
                            Livro-Caixa
                        </Link>
                        <Link href="/erp/financeiro/orcamento">Orçamento e realizado</Link>
                        <Link href="/erp/financeiro/exportacao">Exportação contábil</Link>
                        <Link href="/erp/financeiro/retencao">Retenção documental</Link>
                    </nav>
                </header>
                <form
                    action="/erp/financeiro/livros-e-relatorios"
                    method="get"
                    onSubmit={validate}
                    className="flex flex-wrap items-end gap-4 rounded-xl border border-slate-200 bg-white p-4"
                >
                    <div className="grid gap-1">
                        <label htmlFor="books-from" className="text-sm font-medium">
                            De
                        </label>
                        <input
                            id="books-from"
                            name="from"
                            type="month"
                            required
                            defaultValue={from}
                            className="min-h-10 rounded border px-3"
                        />
                    </div>
                    <div className="grid gap-1">
                        <label htmlFor="books-until" className="text-sm font-medium">
                            Até
                        </label>
                        <input
                            id="books-until"
                            name="until"
                            type="month"
                            required
                            defaultValue={until}
                            className="min-h-10 rounded border px-3"
                        />
                    </div>
                    <button className="min-h-10 rounded bg-slate-900 px-4 font-semibold text-white">
                        Aplicar período
                    </button>
                </form>
                <section aria-labelledby="books-cash-heading" className="space-y-3">
                    <h2 id="books-cash-heading" className="text-xl font-semibold">
                        Livro-Caixa (base de caixa)
                    </h2>
                    <div
                        tabIndex={0}
                        role="region"
                        aria-label="Livro-Caixa por categoria"
                        className="max-w-full overflow-x-auto rounded-lg border border-slate-200"
                    >
                        <table className={table}>
                            <caption className="p-3 text-left">
                                Totais por categoria e direção; transferências, passivo de terceiros e despesas pessoais
                                excluídos.
                            </caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        Categoria
                                    </th>
                                    <th scope="col" className="p-3">
                                        Direção
                                    </th>
                                    <th scope="col" className="p-3">
                                        Total
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {report.cash_book.map((row) => (
                                    <tr key={`${row.category_code}:${row.direction}`} className="border-t">
                                        <th scope="row" className="p-3">
                                            {row.category_name}
                                        </th>
                                        <td className="p-3">
                                            {row.direction === 'entrada' ? 'Recebimentos' : 'Despesas'}
                                        </td>
                                        <td className="p-3 tabular-nums">{cents(row.total_cents)}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>
                {report.legal_form !== 'autonomo_pf' && (
                    <>
                        <PeriodTable title="Receitas e despesas — caixa" rows={report.cash_basis} />
                        <PeriodTable title="Receitas e despesas — competência" rows={report.accrual_basis} />
                    </>
                )}
                <section aria-labelledby="withholding-heading" className="space-y-3">
                    <h2 id="withholding-heading" className="text-xl font-semibold">
                        Retenções de notas fiscais
                    </h2>
                    <div
                        tabIndex={0}
                        role="region"
                        aria-label="Retenções por mês e pagador"
                        className="max-w-full overflow-x-auto rounded-lg border border-slate-200"
                    >
                        <table className={table}>
                            <caption className="p-3 text-left">
                                IRRF, CSRF e ISS por mês, pagador e nota. Notas canceladas não são incluídas.
                            </caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        Mês
                                    </th>
                                    <th scope="col" className="p-3">
                                        Pagador
                                    </th>
                                    <th scope="col" className="p-3">
                                        Nota
                                    </th>
                                    <th scope="col" className="p-3">
                                        IRRF
                                    </th>
                                    <th scope="col" className="p-3">
                                        CSRF
                                    </th>
                                    <th scope="col" className="p-3">
                                        ISS
                                    </th>
                                    <th scope="col" className="p-3">
                                        Total
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {report.withholding.map((row, index) => (
                                    <tr key={`${row.invoice_number}:${index}`} className="border-t">
                                        <th scope="row" className="p-3">
                                            {monthName(row.month)}
                                        </th>
                                        <td className="p-3">
                                            {row.payer} · contato {row.payer_id} · {row.payer_document_masked}
                                        </td>
                                        <td className="p-3">{row.invoice_number}</td>
                                        <td className="p-3">{cents(row.irrf_cents)}</td>
                                        <td className="p-3">{cents(row.csrf_cents)}</td>
                                        <td className="p-3">{cents(row.iss_cents)}</td>
                                        <td className="p-3">{cents(row.total_cents)}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                    {report.withholding.length === 0 && (
                        <p className="text-sm text-slate-600">Nenhuma retenção no período.</p>
                    )}
                </section>
                <section aria-labelledby="withholding-totals-heading" className="space-y-3">
                    <h2 id="withholding-totals-heading" className="text-lg font-semibold">
                        Totais por mês e pagador
                    </h2>
                    <div
                        tabIndex={0}
                        role="region"
                        aria-label="Totais de retenção por mês e pagador"
                        className="max-w-full overflow-x-auto rounded-lg border border-slate-200"
                    >
                        <table className={table}>
                            <caption className="p-3 text-left">
                                Somatório de IRRF, CSRF e ISS para cada contato e mês.
                            </caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        Mês
                                    </th>
                                    <th scope="col" className="p-3">
                                        Pagador
                                    </th>
                                    <th scope="col" className="p-3">
                                        Total retido
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {report.withholding_totals.map((row) => (
                                    <tr key={`${row.month}:${row.payer_id}`} className="border-t">
                                        <th scope="row" className="p-3">
                                            {monthName(row.month)}
                                        </th>
                                        <td className="p-3">
                                            {row.payer} · contato {row.payer_id} · {row.payer_document_masked}
                                        </td>
                                        <td className="p-3 tabular-nums">{cents(row.total_cents)}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>
                {report.legal_form === 'autonomo_pf' && (
                    <>
                        <section role="note" className="rounded-lg border border-amber-300 bg-amber-50 p-4">
                            <h2 className="font-semibold">Carnê-Leão — base de caixa</h2>
                            <p className="mt-1 text-sm">
                                Somente despesas indispensáveis à atividade podem ser dedutíveis. Despesas pessoais
                                ficam fora deste livro e aparecem apenas na visão de gestão.
                            </p>
                        </section>
                        <PeriodTable
                            title="Livro-Caixa mensal — recebimentos PF/PJ e despesas dedutíveis"
                            rows={report.autonomo.map((row) => ({
                                month: row.month,
                                direction: autonomoDirection(row),
                                total_cents: row.total_cents,
                            }))}
                        />
                        <PeriodTable
                            title="Resumo anual do Carnê-Leão"
                            rows={report.autonomo_year_summary.map((row) => ({
                                month: row.month,
                                direction: autonomoDirection(row),
                                total_cents: row.total_cents,
                            }))}
                        />
                    </>
                )}
                <section aria-labelledby="third-party-heading" className="rounded-lg border border-slate-200 p-4">
                    <h2 id="third-party-heading" className="text-lg font-semibold">
                        Subledger de valores de terceiros
                    </h2>
                    <p className="mt-1 text-sm text-slate-700">
                        Saldo atual do passivo de valores de terceiros. Esses valores não são receita e não integram o
                        Carnê-Leão.
                    </p>
                    <div
                        tabIndex={0}
                        role="region"
                        aria-label="Saldos de valores de terceiros por cliente e processo"
                        className="mt-3 overflow-x-auto rounded border border-slate-200"
                    >
                        <table className={table}>
                            <caption className="sr-only">Saldo atual da obrigação de valores de terceiros</caption>
                            <thead className="bg-slate-50">
                                <tr>
                                    <th scope="col" className="p-3">
                                        Cliente
                                    </th>
                                    <th scope="col" className="p-3">
                                        Processo
                                    </th>
                                    <th scope="col" className="p-3">
                                        Recebimentos abertos
                                    </th>
                                    <th scope="col" className="p-3">
                                        Saldo da obrigação
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {report.third_party_subledger.map((row, index) => (
                                    <tr key={`${row.client_name}-${index}`} className="border-t">
                                        <td className="p-3">{row.client_name}</td>
                                        <td className="p-3">{row.case_reference ?? '—'}</td>
                                        <td className="p-3">{row.receipt_count}</td>
                                        <td className="p-3 font-medium">{cents(row.balance_cents)}</td>
                                    </tr>
                                ))}
                                {report.third_party_subledger.length === 0 && (
                                    <tr>
                                        <td className="p-3 text-slate-600" colSpan={4}>
                                            Não há valores de terceiros pendentes.
                                        </td>
                                    </tr>
                                )}
                            </tbody>
                        </table>
                    </div>
                </section>
                {report.legal_form === 'autonomo_pf' && (
                    <p className="text-sm text-slate-600">
                        Despesas pessoais na visão de gestão: {cents(report.personal_expenses_cents)}. Não integram o
                        Livro-Caixa.
                    </p>
                )}
            </main>
        </ErpLayout>
    );
}
