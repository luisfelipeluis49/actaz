import { Form, Head } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatMoneyCents } from '../../../i18n/money';
import { formatIsoDateBR } from '../../../i18n/cases';

type Line = {
    date: string;
    description: string;
    minutes: number;
    billable: boolean;
    hours: string;
    band: string;
    member_name: string | null;
    rate_cents: string | null;
    amount_cents: string | null;
};
type Subtotal = { band: string; hours: string; rate_cents: string; amount_cents: string };
type Report = {
    lines: Line[];
    subtotals: Subtotal[];
    total_minutes: number;
    total_hours: string;
    billable_hours: string;
    non_billable_hours: string;
    total_amount_cents: string;
    masked: boolean;
    warning: boolean;
};
export default function Report({
    firm,
    case_id,
    report_title,
    report,
    from,
    until,
}: {
    firm: { name: string };
    case_id: number;
    report_title: string;
    report: Report;
    from: string;
    until: string;
}) {
    return (
        <ErpLayout firmName={firm.name} title="Relatório de horas" compact>
            <Head title="Relatório de horas" />
            <main className="mx-auto w-full max-w-6xl space-y-5 p-4 sm:p-6 print:p-0">
                <header className="flex flex-wrap items-end justify-between gap-4">
                    <div>
                        <h1 className="text-2xl font-semibold">{report_title}</h1>
                    </div>
                    <Form
                        action="/erp/horas/relatorio"
                        method="get"
                        aria-label="Filtrar período do relatório"
                        className="flex flex-wrap items-end gap-3 print:hidden"
                    >
                        <input type="hidden" name="case_id" value={case_id} />
                        <label className="text-sm">
                            De
                            <input
                                className="mt-1 block min-h-12 rounded border p-2 text-base"
                                type="date"
                                name="from"
                                defaultValue={from}
                            />
                        </label>
                        <label className="text-sm">
                            Até
                            <input
                                className="mt-1 block min-h-12 rounded border p-2 text-base"
                                type="date"
                                name="until"
                                defaultValue={until}
                            />
                        </label>
                        <button className="min-h-12 rounded bg-blue-700 px-3 py-2 text-sm font-semibold text-white">
                            Filtrar
                        </button>
                        <a
                            className="rounded border px-3 py-2 text-sm font-semibold"
                            href={`/erp/horas/relatorio.csv?case_id=${case_id}&from=${from}&until=${until}`}
                        >
                            Baixar CSV
                        </a>
                        <button
                            type="button"
                            onClick={() => window.print()}
                            className="rounded border px-3 py-2 text-sm font-semibold"
                        >
                            Imprimir
                        </button>
                    </Form>
                </header>
                {report.warning && (
                    <p
                        role="status"
                        className="rounded border border-amber-500 bg-amber-50 p-3 text-amber-950 print:hidden"
                    >
                        Atenção: o contrato prevê tarifas diferentes por faixa. O relatório apresenta subtotais por
                        faixa, sem expor a remuneração interna.
                    </p>
                )}
                <div
                    role="region"
                    aria-label="Atividades realizadas no período"
                    tabIndex={0}
                    className="overflow-x-auto rounded-lg border border-slate-200 bg-white"
                >
                    <table className="min-w-[700px] w-full text-left text-sm">
                        <caption className="sr-only">Atividades realizadas no período</caption>
                        <thead className="bg-slate-100">
                            <tr>
                                <th scope="col" className="p-3">
                                    Data
                                </th>
                                <th scope="col" className="p-3">
                                    Atividade
                                </th>
                                <th scope="col" className="p-3">
                                    Tipo de hora
                                </th>
                                {!report.masked && (
                                    <>
                                        <th scope="col" className="p-3">
                                            Faixa
                                        </th>
                                        <th scope="col" className="p-3 print:hidden">
                                            Integrante
                                        </th>
                                        <th scope="col" className="p-3">
                                            Tarifa/hora
                                        </th>
                                        <th scope="col" className="p-3">
                                            Valor
                                        </th>
                                    </>
                                )}
                                <th scope="col" className="p-3">
                                    Horas
                                </th>
                            </tr>
                        </thead>
                        <tbody>
                            {report.lines.map((line, index) => (
                                <tr key={`${line.date}-${index}`} className="border-t">
                                    <td className="p-3">{formatIsoDateBR(line.date)}</td>
                                    <td className="p-3">{line.description}</td>
                                    <td className="p-3">{line.billable ? 'Faturável' : 'Não faturável'}</td>
                                    {!report.masked && (
                                        <>
                                            <td className="p-3">{line.band}</td>
                                            <td className="p-3 print:hidden">{line.member_name}</td>
                                            <td className="p-3">
                                                {line.rate_cents ? formatMoneyCents(line.rate_cents) : '—'}
                                            </td>
                                            <td className="p-3">
                                                {line.amount_cents ? formatMoneyCents(line.amount_cents) : '—'}
                                            </td>
                                        </>
                                    )}
                                    <td className="p-3">{line.hours}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
                {report.warning && (
                    <div
                        role="region"
                        aria-label="Subtotais por faixa"
                        tabIndex={0}
                        className="overflow-x-auto rounded-lg border border-slate-200 bg-white"
                    >
                        <h2 className="p-4 font-semibold">Subtotais por faixa</h2>
                        <table className="min-w-[500px] w-full text-left text-sm">
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        Faixa
                                    </th>
                                    <th scope="col" className="p-3">
                                        Horas
                                    </th>
                                    <th scope="col" className="p-3">
                                        Tarifa contratada
                                    </th>
                                    <th scope="col" className="p-3">
                                        Subtotal
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {report.subtotals.map((item) => (
                                    <tr key={item.band} className="border-t">
                                        <td className="p-3">{item.band}</td>
                                        <td className="p-3">{item.hours}</td>
                                        <td className="p-3">{formatMoneyCents(item.rate_cents)}</td>
                                        <td className="p-3">{formatMoneyCents(item.amount_cents)}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
                <section className="rounded-lg border border-slate-200 bg-white p-5">
                    <h2 className="text-lg font-semibold">Totais do período</h2>
                    <dl className="mt-3 grid gap-3 sm:grid-cols-2">
                        <div>
                            <dt className="text-sm text-slate-600">Horas totais</dt>
                            <dd className="text-xl font-semibold">{report.total_hours}</dd>
                        </div>
                        <div>
                            <dt className="text-sm text-slate-600">Horas faturáveis</dt>
                            <dd className="text-xl font-semibold">{report.billable_hours}</dd>
                        </div>
                        <div>
                            <dt className="text-sm text-slate-600">Horas não faturáveis</dt>
                            <dd className="text-xl font-semibold">{report.non_billable_hours}</dd>
                        </div>
                        <div>
                            <dt className="text-sm text-slate-600">Valor total</dt>
                            <dd className="text-xl font-semibold">{formatMoneyCents(report.total_amount_cents)}</dd>
                        </div>
                    </dl>
                </section>
            </main>
        </ErpLayout>
    );
}
