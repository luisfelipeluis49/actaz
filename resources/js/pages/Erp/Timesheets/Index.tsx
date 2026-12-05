import { Form, Head, Link } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatMoneyCents } from '../../../i18n/money';
import { formatIsoDateBR } from '../../../i18n/cases';
import { timeEntryStatusLabels } from '../../../i18n/timesheets';
import { useState } from 'react';

type CaseOption = { id: number; title: string };
type Entry = {
    id: number;
    legal_case_id: number;
    case_title: string;
    worked_on: string;
    minutes: number;
    description: string;
    billable: boolean;
    status: string;
    rate_cents?: string | null;
    amount_cents?: string | null;
};
type Props = { firm: { name: string }; cases: CaseOption[]; entries: Entry[]; is_admin: boolean };

const panel = 'rounded-lg border border-slate-200 bg-white p-5 shadow-sm';
const control = 'mt-1 block w-full rounded-md border border-slate-300 px-3 py-2 text-sm';

function BillableField({ initialValue }: { initialValue: boolean }) {
    const [billable, setBillable] = useState(initialValue);

    return (
        <label className="flex items-center gap-2 text-sm">
            <input type="hidden" name="billable" value={String(billable)} />
            <input type="checkbox" checked={billable} onChange={(event) => setBillable(event.target.checked)} />
            Faturável
        </label>
    );
}

export default function Index({ firm, cases, entries, is_admin }: Props) {
    return (
        <ErpLayout firmName={firm.name} title="Horas" compact>
            <Head title="Horas" />
            <main className="mx-auto w-full max-w-6xl space-y-6 p-4 sm:p-6">
                <header className="flex flex-wrap items-center justify-between gap-3">
                    <div>
                        <h1 className="text-2xl font-semibold">Horas</h1>
                        <p className="mt-1 text-sm text-slate-600">Sua semana de atividades</p>
                    </div>
                    <div className="flex flex-wrap gap-3 text-sm">
                        <Link className="text-blue-700 underline" href="/erp/horas/aprovacoes">
                            Fila de aprovação
                        </Link>
                        {is_admin && (
                            <>
                                <Link className="text-blue-700 underline" href="/erp/horas/tarifas">
                                    Faixas e tarifas
                                </Link>
                                {cases[0] && (
                                    <Link
                                        className="text-blue-700 underline"
                                        href={`/erp/horas/processos/${cases[0].id}/configuracao`}
                                    >
                                        Cobrança do processo
                                    </Link>
                                )}
                            </>
                        )}
                    </div>
                </header>
                {is_admin && cases.length > 0 && (
                    <section className={panel} aria-labelledby="report-heading">
                        <h2 id="report-heading" className="text-lg font-semibold">
                            Relatório do cliente
                        </h2>
                        <Form
                            action="/erp/horas/relatorio"
                            method="get"
                            aria-label="Selecionar processo para o relatório"
                            className="mt-3 flex flex-wrap items-end gap-3"
                        >
                            <label className="text-sm">
                                Processo
                                <select className={control} name="case_id" required defaultValue={cases[0].id}>
                                    {cases.map((item) => (
                                        <option key={item.id} value={item.id}>
                                            {item.title}
                                        </option>
                                    ))}
                                </select>
                            </label>
                            <button className="min-h-12 rounded bg-blue-700 px-4 py-2 text-sm font-semibold text-white">
                                Abrir relatório
                            </button>
                        </Form>
                    </section>
                )}
                <section className={panel} aria-labelledby="entry-heading">
                    <h2 id="entry-heading" className="text-lg font-semibold">
                        Registrar atividade
                    </h2>
                    <Form
                        action="/erp/horas"
                        method="post"
                        aria-label="Registrar atividade"
                        className="mt-4 grid gap-4 sm:grid-cols-2"
                    >
                        <label className="text-sm font-medium">
                            Processo
                            <select className={control} name="legal_case_id" required defaultValue="">
                                <option value="" disabled>
                                    Selecione
                                </option>
                                {cases.map((item) => (
                                    <option key={item.id} value={item.id}>
                                        {item.title}
                                    </option>
                                ))}
                            </select>
                        </label>
                        <label className="text-sm font-medium">
                            Data
                            <input className={`${control} min-h-12 text-base`} type="date" name="worked_on" required />
                        </label>
                        <label className="text-sm font-medium">
                            Duração
                            <input
                                className={`${control} min-h-12 text-base`}
                                name="duration"
                                inputMode="text"
                                placeholder="1h30, 1:30 ou 90"
                                required
                                aria-describedby="duration-help"
                            />
                            <span id="duration-help" className="mt-1 block text-xs font-normal text-slate-600">
                                Informe horas e minutos ou o total em minutos.
                            </span>
                        </label>
                        <div className="self-end pb-2">
                            <BillableField initialValue />
                        </div>
                        <label className="text-sm font-medium sm:col-span-2">
                            Descrição da atividade
                            <textarea
                                className={`${control} min-h-12 text-base`}
                                name="description"
                                maxLength={500}
                                required
                                rows={3}
                            />
                        </label>
                        <div className="sm:col-span-2">
                            <button className="min-h-12 rounded-md bg-blue-700 px-4 py-2 text-sm font-semibold text-white hover:bg-blue-800">
                                Salvar rascunho
                            </button>
                        </div>
                    </Form>
                </section>
                <section className={panel} aria-labelledby="week-heading">
                    <h2 id="week-heading" className="text-lg font-semibold">
                        Atividades recentes
                    </h2>
                    <div
                        role="region"
                        aria-label="Atividades da semana"
                        tabIndex={0}
                        className="mt-4 overflow-x-auto rounded-md border border-slate-200"
                    >
                        <table className="min-w-[720px] w-full text-left text-sm">
                            <caption className="sr-only">Atividades da semana</caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        Data
                                    </th>
                                    <th scope="col" className="p-3">
                                        Processo
                                    </th>
                                    <th scope="col" className="p-3">
                                        Atividade
                                    </th>
                                    <th scope="col" className="p-3">
                                        Duração
                                    </th>
                                    <th scope="col" className="p-3">
                                        Tipo de hora
                                    </th>
                                    <th scope="col" className="p-3">
                                        Estado
                                    </th>
                                    {is_admin && (
                                        <th scope="col" className="p-3">
                                            Valor
                                        </th>
                                    )}
                                    <th scope="col" className="p-3">
                                        Ações
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {entries.map((entry) => (
                                    <tr key={entry.id} className="border-t border-slate-200 align-top">
                                        <td className="p-3">{formatIsoDateBR(entry.worked_on)}</td>
                                        <td className="p-3">{entry.case_title}</td>
                                        <td className="max-w-sm p-3">{entry.description}</td>
                                        <td className="p-3">
                                            {Math.floor(entry.minutes / 60)}h
                                            {String(entry.minutes % 60).padStart(2, '0')}
                                        </td>
                                        <td className="p-3">{entry.billable ? 'Faturável' : 'Não faturável'}</td>
                                        <td className="p-3">{timeEntryStatusLabels[entry.status] ?? entry.status}</td>
                                        {is_admin && (
                                            <td className="p-3">
                                                {entry.amount_cents ? formatMoneyCents(entry.amount_cents) : '—'}
                                            </td>
                                        )}
                                        <td className="space-y-2 p-3">
                                            {['rascunho', 'enviado'].includes(entry.status) && (
                                                <details>
                                                    <summary className="min-h-12 cursor-pointer py-3 text-blue-700 underline">
                                                        Editar
                                                    </summary>
                                                    <Form
                                                        action={`/erp/horas/${entry.id}`}
                                                        method="put"
                                                        aria-label={`Editar atividade ${entry.id}`}
                                                        className="mt-2 grid min-w-56 gap-2"
                                                    >
                                                        <label className="text-xs">
                                                            Data
                                                            <input
                                                                className="mt-1 block min-h-12 w-full rounded border p-2 text-base"
                                                                type="date"
                                                                name="worked_on"
                                                                defaultValue={entry.worked_on}
                                                                required
                                                            />
                                                        </label>
                                                        <label className="text-xs">
                                                            Duração
                                                            <input
                                                                className="mt-1 block min-h-12 w-full rounded border p-2 text-base"
                                                                name="duration"
                                                                defaultValue={`${Math.floor(entry.minutes / 60)}:${String(entry.minutes % 60).padStart(2, '0')}`}
                                                                required
                                                            />
                                                        </label>
                                                        <label className="text-xs">
                                                            Descrição
                                                            <textarea
                                                                className="mt-1 block min-h-12 w-full rounded border p-2 text-base"
                                                                name="description"
                                                                defaultValue={entry.description}
                                                                maxLength={500}
                                                                required
                                                                rows={3}
                                                            />
                                                        </label>
                                                        <BillableField initialValue={entry.billable} />
                                                        <button className="min-h-12 rounded bg-blue-700 px-3 py-2 font-medium text-white">
                                                            Salvar alterações
                                                        </button>
                                                    </Form>
                                                </details>
                                            )}
                                            {entry.status === 'rascunho' && (
                                                <Form
                                                    action={`/erp/horas/${entry.id}/enviar`}
                                                    method="post"
                                                    aria-label={`Enviar atividade ${entry.id} para aprovação`}
                                                >
                                                    <button className="min-h-12 text-blue-700 underline">Enviar</button>
                                                </Form>
                                            )}
                                            {['rascunho', 'enviado'].includes(entry.status) && (
                                                <Form
                                                    action={`/erp/horas/${entry.id}`}
                                                    method="delete"
                                                    aria-label={`Excluir atividade ${entry.id}`}
                                                >
                                                    <button className="min-h-12 text-red-700 underline">Excluir</button>
                                                </Form>
                                            )}
                                        </td>
                                    </tr>
                                ))}
                                {entries.length === 0 && (
                                    <tr>
                                        <td className="p-4 text-slate-600" colSpan={is_admin ? 8 : 7}>
                                            Nenhuma atividade nesta semana.
                                        </td>
                                    </tr>
                                )}
                            </tbody>
                        </table>
                    </div>
                </section>
            </main>
        </ErpLayout>
    );
}
