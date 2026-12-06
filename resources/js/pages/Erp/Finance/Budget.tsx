import { Head, router } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money';

type Category = { id: number; name: string; nature: string; active: boolean };
type BudgetLine = {
    id: number;
    category_id: number;
    category_name: string;
    month: number;
    planned_cents: string;
    actual_cents: string;
    variance_cents: string;
    variance_bps: string | null;
};
type Props = {
    firm: { name: string };
    year: number;
    lines: BudgetLine[];
    budgets: { id: number; year: number }[];
    categories: Category[];
    can_manage: boolean;
    recognition: string;
    legal_form: string;
    personal_expenses: string;
};

const months = [
    'Janeiro',
    'Fevereiro',
    'Março',
    'Abril',
    'Maio',
    'Junho',
    'Julho',
    'Agosto',
    'Setembro',
    'Outubro',
    'Novembro',
    'Dezembro',
];
const eligible = (category: Category) =>
    category.active && !['transferencia', 'passivo_terceiros', 'despesa_pessoal'].includes(category.nature);
const keyFor = (category: number, month: number) => `${category}:${month}`;
const centsToInput = (value: string) => {
    const amount = BigInt(value);
    const absolute = amount < 0n ? -amount : amount;
    return `${amount < 0n ? '-' : ''}${absolute / 100n},${(absolute % 100n).toString().padStart(2, '0')}`;
};
function inputToCents(value: string): string | null {
    const normalized = value.trim().replace(/\./g, '').replace(',', '.');
    if (!/^\d+(\.\d{1,2})?$/.test(normalized)) return null;
    const [reais, cents = ''] = normalized.split('.');
    try {
        return (BigInt(reais) * 100n + BigInt(cents.padEnd(2, '0') || '0')).toString();
    } catch {
        return null;
    }
}

export default function Budget({
    firm,
    year,
    lines,
    budgets,
    categories,
    can_manage,
    recognition,
    legal_form,
    personal_expenses,
}: Props) {
    const rows = categories.filter(eligible);
    const defaultCopySource =
        budgets.find((budget) => budget.year === year - 1)?.year ??
        budgets.find((budget) => budget.year !== year)?.year ??
        year - 1;
    const initial: Record<string, string> = {};
    for (const line of lines) initial[keyFor(line.category_id, line.month)] = centsToInput(line.planned_cents);
    const [values, setValues] = useState(initial);
    function summarized(period: 'trimestre' | 'ano') {
        const totals = new Map<string, { period: string; category: string; planned: bigint; actual: bigint }>();
        for (const line of lines) {
            const label = period === 'ano' ? String(year) : `T${Math.ceil(line.month / 3)}`;
            const key = `${label}:${line.category_name}`;
            const current = totals.get(key) ?? { period: label, category: line.category_name, planned: 0n, actual: 0n };
            current.planned += BigInt(line.planned_cents);
            current.actual += BigInt(line.actual_cents);
            totals.set(key, current);
        }
        return Array.from(totals.values()).map((row) => ({
            ...row,
            variance: row.actual - row.planned,
            varianceBps: row.planned === 0n ? null : (((row.actual - row.planned) * 10_000n) / row.planned).toString(),
        }));
    }
    const quarterly = summarized('trimestre');
    const annual = summarized('ano');

    function save(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        const serialized = rows.flatMap((category) =>
            months.map((_, index) => {
                const month = index + 1;
                const planned = inputToCents(values[keyFor(category.id, month)] ?? '0');
                const existing = lines.find((line) => line.category_id === category.id && line.month === month);
                return {
                    line_id: existing && existing.id > 0 ? existing.id : undefined,
                    category_id: category.id,
                    month,
                    planned_cents: planned ?? '-1',
                };
            }),
        );
        router.post('/erp/financeiro/orcamento', {
            budget_id: budgets.find((budget) => budget.year === year)?.id,
            year,
            lines: serialized,
        });
    }

    function copy(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        const data = new FormData(event.currentTarget);
        router.post('/erp/financeiro/orcamento/copias', {
            from_year: Number(data.get('from_year')),
            to_year: Number(data.get('to_year')),
            adjustment_bps: Math.round(Number(data.get('adjustment_percent')) * 100),
        });
    }

    return (
        <ErpLayout firmName={firm.name} title="Orçamento e realizado" compact>
            <Head title={`Orçamento ${year} · ActaZ`} />
            <main className="mx-auto max-w-6xl space-y-6">
                <header className="space-y-2">
                    <h1 className="text-2xl font-semibold">Orçamento e realizado</h1>
                    <p className="text-sm text-slate-700">
                        Valores em reais. Base fiscal ativa para o realizado:{' '}
                        <strong>{recognition === 'caixa' ? 'caixa' : 'competência'}</strong>.
                    </p>
                </header>
                {legal_form === 'autonomo_pf' && (
                    <p className="rounded-lg border border-amber-300 bg-amber-50 p-4 text-sm">
                        Despesas pessoais na visão de gestão: {formatFinanceCents(personal_expenses)}. Permanecem fora
                        do orçamento fiscal e do Livro-Caixa.
                    </p>
                )}
                <form action="/erp/financeiro/orcamento" method="get" className="flex flex-wrap items-end gap-4">
                    <div className="grid gap-1">
                        <label htmlFor="budget-year" className="text-sm font-medium">
                            Ano do orçamento
                        </label>
                        <input
                            id="budget-year"
                            name="year"
                            type="number"
                            min="1900"
                            max="2200"
                            required
                            defaultValue={year}
                            className="min-h-10 rounded border px-3"
                        />
                    </div>
                    <button
                        type="submit"
                        className="min-h-10 rounded border border-slate-300 px-4 py-2 text-sm font-semibold"
                    >
                        Abrir ano
                    </button>
                </form>
                {can_manage && (
                    <form
                        onSubmit={copy}
                        className="flex flex-wrap items-end gap-4 rounded-xl border border-slate-200 bg-white p-4"
                    >
                        <div className="grid gap-1">
                            <label htmlFor="budget-from-year" className="text-sm font-medium">
                                Copiar orçamento do ano
                            </label>
                            <select
                                id="budget-from-year"
                                name="from_year"
                                defaultValue={defaultCopySource}
                                className="min-h-10 rounded border px-3"
                            >
                                {budgets.map((budget) => (
                                    <option key={budget.id} value={budget.year}>
                                        {budget.year}
                                    </option>
                                ))}
                            </select>
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="budget-to-year" className="text-sm font-medium">
                                Para o ano
                            </label>
                            <input
                                id="budget-to-year"
                                name="to_year"
                                type="number"
                                min="1900"
                                max="2200"
                                defaultValue={year}
                                className="min-h-10 rounded border px-3"
                            />
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="budget-adjustment" className="text-sm font-medium">
                                Ajuste (%)
                            </label>
                            <input
                                id="budget-adjustment"
                                name="adjustment_percent"
                                type="number"
                                step="0.01"
                                defaultValue="0"
                                className="min-h-10 rounded border px-3"
                                aria-describedby="budget-adjustment-help"
                            />
                            <span id="budget-adjustment-help" className="text-xs text-slate-600">
                                Arredondado metade para cima em cada valor mensal.
                            </span>
                        </div>
                        <button
                            type="submit"
                            className="min-h-10 rounded bg-slate-900 px-4 text-sm font-semibold text-white"
                        >
                            Copiar
                        </button>
                    </form>
                )}
                <form onSubmit={save} className="space-y-4">
                    <div
                        tabIndex={0}
                        role="region"
                        aria-label="Grade de orçamento por categoria e mês"
                        className="max-w-full overflow-x-auto rounded-lg border border-slate-200 focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2"
                    >
                        <table className="min-w-[1120px] border-collapse text-left text-sm">
                            <caption className="p-3 text-left font-semibold">
                                Orçamento mensal por categoria — {year}
                            </caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="sticky left-0 bg-slate-100 p-3">
                                        Categoria
                                    </th>
                                    {months.map((month) => (
                                        <th scope="col" key={month} className="p-3">
                                            {month}
                                        </th>
                                    ))}
                                </tr>
                            </thead>
                            <tbody>
                                {rows.map((category) => (
                                    <tr key={category.id} className="border-t">
                                        <th scope="row" className="sticky left-0 min-w-48 bg-white p-3 font-medium">
                                            {category.name}
                                        </th>
                                        {months.map((month, index) => {
                                            const monthNumber = index + 1;
                                            const cellKey = keyFor(category.id, monthNumber);
                                            return (
                                                <td key={month} className="p-2">
                                                    <label className="sr-only" htmlFor={`budget-${cellKey}`}>
                                                        {category.name} — {month} — valor planejado em reais
                                                    </label>
                                                    <input
                                                        id={`budget-${cellKey}`}
                                                        type="text"
                                                        inputMode="decimal"
                                                        value={values[cellKey] ?? '0,00'}
                                                        disabled={!can_manage}
                                                        onChange={(event) =>
                                                            setValues((current) => ({
                                                                ...current,
                                                                [cellKey]: event.target.value,
                                                            }))
                                                        }
                                                        className="min-h-10 w-28 rounded border border-slate-300 px-2 text-right tabular-nums disabled:bg-slate-50"
                                                    />
                                                </td>
                                            );
                                        })}
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                    {can_manage && (
                        <button
                            type="submit"
                            className="min-h-10 rounded bg-slate-900 px-4 py-2 text-sm font-semibold text-white"
                        >
                            Salvar orçamento
                        </button>
                    )}
                </form>
                <section aria-labelledby="budget-actual-heading" className="space-y-3">
                    <h2 id="budget-actual-heading" className="text-xl font-semibold">
                        Orçado × realizado
                    </h2>
                    <div
                        tabIndex={0}
                        role="region"
                        aria-label="Relatório de orçamento e realizado"
                        className="max-w-full overflow-x-auto rounded-lg border border-slate-200"
                    >
                        <table className="min-w-[720px] w-full text-left text-sm">
                            <caption className="p-3 text-left">
                                Variação = realizado menos planejado. Valores inteiros em centavos.
                            </caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        Categoria
                                    </th>
                                    <th scope="col" className="p-3">
                                        Mês
                                    </th>
                                    <th scope="col" className="p-3">
                                        Planejado
                                    </th>
                                    <th scope="col" className="p-3">
                                        Realizado
                                    </th>
                                    <th scope="col" className="p-3">
                                        Variação
                                    </th>
                                    <th scope="col" className="p-3">
                                        Variação (bps)
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {lines.map((line) => (
                                    <tr key={`${line.category_id}:${line.month}`} className="border-t">
                                        <th scope="row" className="p-3 font-medium">
                                            {line.category_name}
                                        </th>
                                        <td className="p-3">{months[line.month - 1]}</td>
                                        <td className="p-3 tabular-nums">{formatFinanceCents(line.planned_cents)}</td>
                                        <td className="p-3 tabular-nums">{formatFinanceCents(line.actual_cents)}</td>
                                        <td className="p-3 tabular-nums">{formatFinanceCents(line.variance_cents)}</td>
                                        <td className="p-3 tabular-nums">{line.variance_bps ?? '—'}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                    {lines.length === 0 && (
                        <p className="text-sm text-slate-600">
                            Cadastre categorias e salve o orçamento para ver o realizado.
                        </p>
                    )}
                </section>
                {['trimestres' as const, 'ano' as const].map((label) => {
                    const summary = label === 'ano' ? annual : quarterly;
                    return (
                        <section key={label} aria-labelledby={`budget-${label}-heading`} className="space-y-3">
                            <h2 id={`budget-${label}-heading`} className="text-xl font-semibold">
                                Orçado × realizado — por {label === 'ano' ? 'ano' : 'trimestre'}
                            </h2>
                            <div
                                tabIndex={0}
                                role="region"
                                aria-label={`Resumo anual e trimestral ${label}`}
                                className="max-w-full overflow-x-auto rounded-lg border border-slate-200"
                            >
                                <table className="min-w-[700px] w-full text-left text-sm">
                                    <caption className="p-3 text-left">
                                        Totais derivados das linhas mensais; variação em centavos e pontos-base.
                                    </caption>
                                    <thead className="bg-slate-100">
                                        <tr>
                                            <th scope="col" className="p-3">
                                                {label === 'ano' ? 'Ano' : 'Trimestre'}
                                            </th>
                                            <th scope="col" className="p-3">
                                                Categoria
                                            </th>
                                            <th scope="col" className="p-3">
                                                Planejado
                                            </th>
                                            <th scope="col" className="p-3">
                                                Realizado
                                            </th>
                                            <th scope="col" className="p-3">
                                                Variação
                                            </th>
                                            <th scope="col" className="p-3">
                                                Variação (bps)
                                            </th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {summary.map((row) => (
                                            <tr key={`${row.period}:${row.category}`} className="border-t">
                                                <th scope="row" className="p-3">
                                                    {row.period}
                                                </th>
                                                <td className="p-3">{row.category}</td>
                                                <td className="p-3">{formatFinanceCents(row.planned.toString())}</td>
                                                <td className="p-3">{formatFinanceCents(row.actual.toString())}</td>
                                                <td className="p-3">{formatFinanceCents(row.variance.toString())}</td>
                                                <td className="p-3">{row.varianceBps ?? '—'}</td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        </section>
                    );
                })}
            </main>
        </ErpLayout>
    );
}
