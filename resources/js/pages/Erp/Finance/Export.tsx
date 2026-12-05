import { Head } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';

type Props = {
    firm: { name: string };
    from: string;
    until: string;
    zip_available: boolean;
    recognition: string;
    formats: string[];
};
const labels: Record<string, string> = {
    ledger: 'Lançamentos do livro',
    accounts: 'Contas',
    categories: 'Categorias',
    titles: 'Títulos',
    settlements: 'Baixas e liquidações',
    invoices: 'Notas fiscais',
    withholding: 'Retenções de notas',
    expenses: 'Despesas (referências de comprovantes)',
    budget_actual: 'Orçado e realizado',
    third_party_subledger: 'Subledger de valores de terceiros',
    readme: 'README de colunas',
};

export default function FinanceExport({ firm, from, until, zip_available, recognition, formats }: Props) {
    function validate(event: FormEvent<HTMLFormElement>) {
        const form = event.currentTarget;
        const start = form.elements.namedItem('from') as HTMLInputElement;
        const end = form.elements.namedItem('until') as HTMLInputElement;
        if (start.value > end.value) {
            event.preventDefault();
            end.setCustomValidity('O mês final deve ser igual ou posterior ao inicial.');
            end.reportValidity();
        } else {
            end.setCustomValidity('');
        }
    }
    const query = `from=${encodeURIComponent(from)}&until=${encodeURIComponent(until)}`;
    return (
        <ErpLayout firmName={firm.name} title="Exportação contábil" compact>
            <Head title="Exportação contábil · ActaZ" />
            <main className="mx-auto max-w-4xl space-y-6">
                <header className="space-y-2">
                    <h1 className="text-2xl font-semibold">Exportação para o contador</h1>
                    <p className="text-sm text-slate-700">
                        Selecione o período e baixe cada CSV. Todos os valores são inteiros em centavos de BRL; o README
                        descreve as colunas. Campos textuais têm escape de fórmulas.
                    </p>
                    <p className="text-sm text-slate-700">
                        Base fiscal ativa para orçado e realizado:{' '}
                        <strong>{recognition === 'caixa' ? 'caixa' : 'competência'}.</strong>
                    </p>
                </header>
                <form
                    action="/erp/financeiro/exportacao"
                    method="get"
                    onSubmit={validate}
                    className="flex flex-wrap items-end gap-4 rounded-xl border border-slate-200 bg-white p-4"
                >
                    <div className="grid gap-1">
                        <label htmlFor="export-from" className="text-sm font-medium">
                            De
                        </label>
                        <input
                            id="export-from"
                            name="from"
                            type="month"
                            required
                            defaultValue={from}
                            className="min-h-10 rounded border px-3"
                        />
                    </div>
                    <div className="grid gap-1">
                        <label htmlFor="export-until" className="text-sm font-medium">
                            Até
                        </label>
                        <input
                            id="export-until"
                            name="until"
                            type="month"
                            required
                            defaultValue={until}
                            className="min-h-10 rounded border px-3"
                        />
                    </div>
                    <button className="min-h-10 rounded bg-slate-900 px-4 font-semibold text-white">
                        Atualizar período
                    </button>
                </form>
                {!zip_available && (
                    <p className="rounded-lg border border-amber-300 bg-amber-50 p-4 text-sm">
                        O repositório não inclui biblioteca ZIP; os arquivos são baixados individualmente. O subledger
                        apresenta os saldos atuais da obrigação de valores de terceiros, fora das receitas e do
                        Carnê-Leão.
                    </p>
                )}
                <ul className="grid gap-3 sm:grid-cols-2">
                    {formats.map((kind) => (
                        <li key={kind}>
                            <a
                                className="flex min-h-12 items-center justify-between rounded-lg border border-slate-200 bg-white px-4 font-medium hover:bg-slate-50"
                                href={`/erp/financeiro/exportacao/arquivos/${kind}?${query}`}
                            >
                                <span>{labels[kind] ?? kind}</span>
                                <span aria-hidden="true">↓</span>
                            </a>
                        </li>
                    ))}
                </ul>
            </main>
        </ErpLayout>
    );
}
