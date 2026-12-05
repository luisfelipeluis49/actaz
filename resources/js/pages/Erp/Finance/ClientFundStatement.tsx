import { Head, Link } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money.js';
import { clientFundsText as text } from '../../../i18n/client-funds';

type Statement = { id: number; year: number; number: number; contact_id: number; client_name: string; gross_cents: string; fees_cents: string; expenses_cents: string; tax_cents: string; net_cents: string; transferred_on: string; proof_reference: string; tax_description: string | null };
type Item = { receipt_id: number; origin: string; cleared_on: string; legal_case_id: number | null; case_reference: string | null; gross_cents: string; fee_cents: string; expense_cents: string; tax_cents: string; net_cents: string };
type Props = { firm: { name: string }; statement: Statement; items: Item[] };
const money = formatFinanceCents;

export default function ClientFundStatementPage({ firm, statement, items }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={text.statement} compact>
            <Head title={`Prestação ${statement.year}/${String(statement.number).padStart(4, '0')} · ActaZ`} />
            <main className="mx-auto max-w-5xl space-y-6">
                <nav aria-label="Navegação financeira"><Link className="underline" href="/erp/financeiro/valores-de-terceiros">Voltar a valores de terceiros</Link></nav>
                <header className="space-y-2"><p className="text-sm text-slate-600">Prestação de contas · {firm.name}</p><h1 className="text-2xl font-semibold">Nº {statement.year}/{String(statement.number).padStart(4, '0')}</h1><p>Cliente: {statement.client_name}</p><p>Transferido em {statement.transferred_on} · Comprovante: {statement.proof_reference}</p></header>
                <section aria-labelledby="totals-title" className="grid gap-3 rounded-xl border border-slate-200 bg-white p-5 sm:grid-cols-2 lg:grid-cols-3">
                    <h2 id="totals-title" className="sr-only">Resumo financeiro</h2>
                    <p>Valor bruto: <strong>{money(statement.gross_cents)}</strong></p><p>Honorários retidos: <strong>{money(statement.fees_cents)}</strong></p><p>Despesas reembolsadas: <strong>{money(statement.expenses_cents)}</strong></p><p>Tributos retidos: <strong>{money(statement.tax_cents)}</strong>{statement.tax_description ? ` · ${statement.tax_description}` : ''}</p><p className="text-lg font-semibold">Líquido repassado: {money(statement.net_cents)}</p>
                </section>
                <section aria-labelledby="items-title" className="space-y-3"><h2 id="items-title" className="text-lg font-semibold">Recibos incluídos</h2><div role="region" aria-label="Itens da prestação de contas" tabIndex={0} className="overflow-x-auto rounded-lg border border-slate-200"><table className="min-w-[760px] w-full text-left text-sm"><caption className="sr-only">Origem e valores de cada recibo incluído nesta prestação</caption><thead><tr><th className="p-3">Recibo</th><th className="p-3">Origem</th><th className="p-3">Crédito</th><th className="p-3">Processo</th><th className="p-3">Bruto</th><th className="p-3">Honorários</th><th className="p-3">Despesas</th><th className="p-3">Tributos</th><th className="p-3">Líquido</th></tr></thead><tbody>{items.map((item) => <tr key={item.receipt_id} className="border-t"><th scope="row" className="p-3">#{item.receipt_id}</th><td className="p-3">{item.origin.replaceAll('_', ' ')}</td><td className="p-3">{item.cleared_on}</td><td className="p-3">{item.case_reference ?? '—'}</td><td className="p-3">{money(item.gross_cents)}</td><td className="p-3">{money(item.fee_cents)}</td><td className="p-3">{money(item.expense_cents)}</td><td className="p-3">{money(item.tax_cents)}</td><td className="p-3">{money(item.net_cents)}</td></tr>)}</tbody></table></div></section>
                <Link className="inline-flex min-h-11 items-center rounded-md bg-slate-900 px-4 py-2 text-sm font-semibold text-white" href={`/erp/financeiro/valores-de-terceiros/prestacoes/${statement.id}/imprimir`}>Abrir versão para impressão</Link>
            </main>
        </ErpLayout>
    );
}
