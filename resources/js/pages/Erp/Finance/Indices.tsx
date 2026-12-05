import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { collectionText as text } from '../../../i18n/finance-collection';

type IndexRow = { id: number; series: 'ipca' | 'taxa_legal'; month: string; rate_ppm: number };
type Props = { firm: { name: string }; indices: IndexRow[]; can_manage: boolean; bacen_notice: string };
const input = 'min-h-12 rounded-md border border-slate-300 bg-white px-3 py-2 text-base';
const button =
    'inline-flex min-h-12 items-center justify-center rounded-md border border-slate-300 px-4 py-2 text-sm font-semibold hover:bg-slate-100 disabled:opacity-50';
const table = 'min-w-[620px] w-full text-left text-sm';
const datePtBr = (value: string) => {
    const [year, month] = value.split('-');
    return `${month}/${year}`;
};

export default function Indices({ firm, indices, can_manage, bacen_notice }: Props) {
    const form = useForm<{ id: number | null; series: 'ipca' | 'taxa_legal'; month: string; rate_ppm: string }>({
        id: null,
        series: 'ipca',
        month: '',
        rate_ppm: '',
    });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({ ...data, rate_ppm: Number(data.rate_ppm), month: `${data.month}-01` }));
        form.post('/erp/financeiro/indices');
    }
    return (
        <ErpLayout firmName={firm.name} title={text.indices} compact>
            <Head title={`${text.indices} · ActaZ`} />
            <main className="mx-auto max-w-6xl space-y-6 p-2 sm:p-4">
                <header className="flex flex-wrap items-end justify-between gap-3">
                    <div>
                        <p className="text-sm text-slate-600">{text.financeSection}</p>
                        <h1 className="text-2xl font-semibold">{text.indices}</h1>
                    </div>
                    <nav aria-label="Navegação do Financeiro" className="flex flex-wrap gap-2">
                        <Link className={button} href="/erp/financeiro">
                            {text.backToFinance}
                        </Link>
                        <Link className={button} href="/erp/financeiro/fluxo-de-caixa">
                            {text.cashFlow}
                        </Link>
                        <Link className={button} href="/erp/financeiro/inadimplencia">
                            {text.aging}
                        </Link>
                    </nav>
                </header>
                <p className="rounded-lg border border-amber-300 bg-amber-50 p-4 text-sm">
                    {bacen_notice || text.bacenNotice}
                </p>
                {can_manage && (
                    <form
                        onSubmit={submit}
                        aria-label={text.indices}
                        className="grid gap-4 rounded-xl border border-slate-200 bg-white p-4 sm:grid-cols-2"
                    >
                        <h2 className="sm:col-span-2 text-lg font-semibold">{form.data.id ? text.edit : text.save}</h2>
                        <div className="grid gap-1">
                            <label htmlFor="index-series" className="text-sm font-medium">
                                {text.series}
                            </label>
                            <select
                                id="index-series"
                                className={input}
                                value={form.data.series}
                                onChange={(e) => form.setData('series', e.target.value as 'ipca' | 'taxa_legal')}
                            >
                                <option value="ipca">{text.ipca}</option>
                                <option value="taxa_legal">{text.legalRate}</option>
                            </select>
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="index-month" className="text-sm font-medium">
                                {text.indexMonth}
                            </label>
                            <input
                                id="index-month"
                                type="month"
                                required
                                className={input}
                                value={form.data.month}
                                onChange={(e) => form.setData('month', e.target.value)}
                            />
                        </div>
                        <div className="grid gap-1">
                            <label htmlFor="index-rate" className="text-sm font-medium">
                                {text.ratePpm}
                            </label>
                            <input
                                id="index-rate"
                                type="text"
                                inputMode="numeric"
                                pattern="-?[0-9]+"
                                required
                                className={input}
                                value={form.data.rate_ppm}
                                onChange={(e) => form.setData('rate_ppm', e.target.value)}
                            />
                        </div>
                        <div className="flex flex-wrap items-end gap-2">
                            <button className={button} disabled={form.processing}>
                                {text.save}
                            </button>
                            {form.data.id && (
                                <button type="button" className={button} onClick={() => form.reset()}>
                                    Cancelar edição
                                </button>
                            )}
                        </div>
                        {Object.values(form.errors).length > 0 && (
                            <p role="alert" className="sm:col-span-2 text-sm text-red-700">
                                Confira os valores e tente novamente.
                            </p>
                        )}
                    </form>
                )}
                <section aria-labelledby="indices-table-title" className="space-y-3">
                    <h2 id="indices-table-title" className="text-lg font-semibold">
                        {text.registeredValues}
                    </h2>
                    <div
                        role="region"
                        aria-label="Tabela de índices econômicos"
                        tabIndex={0}
                        className="max-w-full overflow-x-auto rounded-lg border border-slate-200"
                    >
                        <table className={table}>
                            <caption className="sr-only">
                                Série mensal, mês e valor armazenado em partes por milhão.
                            </caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        {text.series}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.indexMonth}
                                    </th>
                                    <th scope="col" className="p-3">
                                        {text.ratePpmShort}
                                    </th>
                                    {can_manage && (
                                        <th scope="col" className="p-3">
                                            {text.action}
                                        </th>
                                    )}
                                </tr>
                            </thead>
                            <tbody>
                                {indices.map((row) => (
                                    <tr key={row.id} className="border-t">
                                        <th scope="row" className="p-3 font-medium">
                                            {row.series === 'ipca' ? text.ipca : text.legalRate}
                                        </th>
                                        <td className="p-3">{datePtBr(row.month)}</td>
                                        <td className="p-3 tabular-nums">{row.rate_ppm}</td>
                                        {can_manage && (
                                            <td className="p-3">
                                                <button
                                                    type="button"
                                                    className={button}
                                                    onClick={() =>
                                                        form.setData({
                                                            id: row.id,
                                                            series: row.series,
                                                            month: row.month.slice(0, 7),
                                                            rate_ppm: String(row.rate_ppm),
                                                        })
                                                    }
                                                >
                                                    {text.edit}
                                                </button>
                                            </td>
                                        )}
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                        {indices.length === 0 && <p className="p-4 text-sm text-slate-600">{text.noRows}</p>}
                    </div>
                </section>
            </main>
        </ErpLayout>
    );
}
