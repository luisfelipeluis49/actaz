import { Head } from '@inertiajs/react';
import { formatFinanceCents } from '../../../i18n/finance-money.js';
import { clientFundsText as text } from '../../../i18n/client-funds';

type Statement = { id: number; year: number; number: number; client_name: string; gross_cents: string; fees_cents: string; expenses_cents: string; tax_cents: string; net_cents: string; transferred_on: string; proof_reference: string; tax_description: string | null };
type Item = { receipt_id: number; origin: string; cleared_on: string; case_reference: string | null; gross_cents: string; fee_cents: string; expense_cents: string; tax_cents: string; net_cents: string };
type Props = { firm: { name: string }; statement: Statement; items: Item[] };
const money = formatFinanceCents;

export default function ClientFundPrint({ firm, statement, items }: Props) {
    return (
        <main className="mx-auto max-w-4xl p-6 text-slate-950 print:p-0">
            <Head title={`Prestação ${statement.year}/${String(statement.number).padStart(4, '0')} · ${firm.name}`} />
            <div className="mb-6 flex flex-wrap justify-between gap-3 print:hidden"><a className="underline" href={`/erp/financeiro/valores-de-terceiros/prestacoes/${statement.id}`}>Voltar</a><button className="min-h-10 rounded bg-slate-900 px-4 text-white" onClick={() => window.print()}>Imprimir</button></div>
            <header className="border-b border-slate-300 pb-5"><p className="text-sm">{firm.name}</p><h1 className="mt-2 text-2xl font-semibold">Prestação de contas nº {statement.year}/{String(statement.number).padStart(4, '0')}</h1><p className="mt-2">Cliente: {statement.client_name}</p><p>Transferência: {statement.transferred_on} · Comprovante: {statement.proof_reference}</p></header>
            <section className="grid gap-x-6 gap-y-2 border-b border-slate-300 py-5 sm:grid-cols-2"><p>Total bruto: <strong>{money(statement.gross_cents)}</strong></p><p>Honorários retidos: <strong>{money(statement.fees_cents)}</strong></p><p>Despesas reembolsadas: <strong>{money(statement.expenses_cents)}</strong></p><p>Tributos retidos: <strong>{money(statement.tax_cents)}</strong>{statement.tax_description ? ` · ${statement.tax_description}` : ''}</p><p className="text-lg font-semibold sm:col-span-2">Valor líquido repassado: {money(statement.net_cents)}</p></section>
            <section className="py-5"><h2 className="mb-3 text-lg font-semibold">Recibos incluídos</h2><div className="overflow-x-auto"><table className="min-w-[650px] w-full text-left text-sm"><thead><tr><th className="py-2">Origem</th><th className="py-2">Crédito</th><th className="py-2">Processo</th><th className="py-2">Bruto</th><th className="py-2">Honorários</th><th className="py-2">Despesas</th><th className="py-2">Tributos</th><th className="py-2">Líquido</th></tr></thead><tbody>{items.map((item) => <tr key={item.receipt_id} className="border-t border-slate-200"><td className="py-2">{item.origin.replaceAll('_', ' ')}</td><td className="py-2">{item.cleared_on}</td><td className="py-2">{item.case_reference ?? '—'}</td><td className="py-2">{money(item.gross_cents)}</td><td className="py-2">{money(item.fee_cents)}</td><td className="py-2">{money(item.expense_cents)}</td><td className="py-2">{money(item.tax_cents)}</td><td className="py-2">{money(item.net_cents)}</td></tr>)}</tbody></table></div></section>
            <footer className="border-t border-slate-300 pt-4 text-sm">{text.noMembers}</footer>
            <style>{'@media print { body { background: white; } }'}</style>
        </main>
    );
}
