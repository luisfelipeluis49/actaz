import { Head, Link } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../i18n/finance-money';

type Row = {
    event_id: number;
    legal_case_id: number;
    case_reference: string;
    event_kind: string;
    stage: string;
    owner_kind: string;
    category_code: string;
    finance_title_id: number | null;
    amount_cents: string;
    member_name: string | null;
};
type FeeEvent = {
    id: number;
    legal_case_id: number;
    case_reference: string;
    event_kind: string;
    amount_cents: string;
    stage: string;
    recognition_on: string;
    receivable_title_id: number | null;
};
const stageLabel: Record<string, string> = {
    previsao_condicional: 'Previsão condicional',
    a_receber: 'A receber',
    receita_realizada: 'Receita realizada',
    cancelado: 'Cancelado',
};
const ptDate = (value: string) => {
    const [year, month, day] = value.slice(0, 10).split('-');
    return `${day}/${month}/${year}`;
};
export default function Sucumbencia({
    firm,
    rows,
    events,
}: {
    firm: { name: string };
    rows: Row[];
    events: FeeEvent[];
}) {
    const pending = rows.filter((row) => row.category_code === 'sucumbencia_pendente_rateio');
    const owed = rows.filter((row) => row.category_code === 'sucumbencia_devida_advogado');
    return (
        <ErpLayout firmName={firm.name} title="Honorários de sucumbência">
            <Head title="Honorários de sucumbência — ActaZ" />
            <header className="mb-6 flex flex-wrap items-end justify-between gap-3">
                <div>
                    <p className="text-sm text-slate-600">Financeiro</p>
                    <h1 className="text-2xl font-semibold">Honorários de sucumbência</h1>
                </div>
                <Link
                    href="/erp/financeiro/honorarios-sucumbencia/rateios"
                    className="min-h-12 rounded-md border border-slate-300 px-4 py-3 text-sm"
                >
                    Acordos e vínculos
                </Link>
            </header>
            <section aria-labelledby="fee-events" className="mb-8 rounded-xl border border-slate-200 bg-white p-5">
                <h2 id="fee-events" className="mb-4 text-lg font-semibold">
                    Eventos de honorários
                </h2>
                {events.length === 0 ? (
                    <p className="text-sm text-slate-600">Nenhum evento de honorários registrado.</p>
                ) : (
                    <div
                        tabIndex={0}
                        role="region"
                        aria-label="Eventos de honorários nos processos visíveis"
                        className="max-w-full overflow-x-auto rounded-lg border border-slate-200 focus-visible:outline-2 focus-visible:outline-offset-2"
                    >
                        <table className="min-w-[720px] divide-y divide-slate-200 text-sm">
                            <caption className="sr-only">Eventos e etapas de honorários</caption>
                            <thead className="bg-slate-50 text-left text-xs uppercase text-slate-600">
                                <tr>
                                    <th scope="col" className="p-3">
                                        Processo
                                    </th>
                                    <th scope="col" className="p-3">
                                        Natureza
                                    </th>
                                    <th scope="col" className="p-3">
                                        Etapa
                                    </th>
                                    <th scope="col" className="p-3">
                                        Valor
                                    </th>
                                    <th scope="col" className="p-3">
                                        Reconhecido em
                                    </th>
                                    <th scope="col" className="p-3">
                                        Honorários
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {events.map((event) => (
                                    <tr key={event.id} className="border-t border-slate-100">
                                        <th scope="row" className="p-3 text-left">
                                            {event.case_reference}
                                        </th>
                                        <td className="p-3">
                                            {event.event_kind === 'sucumbencia'
                                                ? 'Sucumbência'
                                                : event.event_kind === 'exito'
                                                  ? 'Êxito'
                                                  : 'Contratual'}
                                        </td>
                                        <td className="p-3">{stageLabel[event.stage] ?? event.stage}</td>
                                        <td className="p-3 font-medium">{formatFinanceCents(event.amount_cents)}</td>
                                        <td className="p-3">{ptDate(event.recognition_on)}</td>
                                        <td className="p-3">
                                            <Link
                                                href={`/erp/juridico/cases/${event.legal_case_id}/honorarios`}
                                                className="underline"
                                            >
                                                Abrir caso
                                            </Link>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
            </section>
            <section
                aria-labelledby="pending-splits"
                className="mb-8 rounded-xl border border-amber-300 bg-amber-50 p-5"
            >
                <h2 id="pending-splits" className="text-lg font-semibold">
                    Sucumbência pendente de rateio
                </h2>
                {pending.length === 0 ? (
                    <p className="mt-2 text-sm">Nenhum valor aguarda rateio.</p>
                ) : (
                    <Rows title="Valores pendentes de rateio" rows={pending} />
                )}
            </section>
            <section aria-labelledby="lawyer-owed" className="rounded-xl border border-slate-200 bg-white p-5">
                <h2 id="lawyer-owed" className="mb-4 text-lg font-semibold">
                    Valores devidos aos advogados
                </h2>
                {owed.length === 0 ? (
                    <p className="text-sm text-slate-600">Nenhum valor registrado como devido.</p>
                ) : (
                    <Rows title="Valores devidos a advogados" rows={owed} />
                )}
            </section>
        </ErpLayout>
    );
}
function Rows({ title, rows }: { title: string; rows: Row[] }) {
    return (
        <div
            tabIndex={0}
            role="region"
            aria-label={title}
            className="mt-4 max-w-full overflow-x-auto rounded-lg border border-slate-200 focus-visible:outline-2 focus-visible:outline-offset-2"
        >
            <table className="min-w-[720px] divide-y divide-slate-200 text-sm">
                <caption className="sr-only">{title}</caption>
                <thead className="bg-slate-50 text-left text-xs uppercase text-slate-600">
                    <tr>
                        <th scope="col" className="p-3">
                            Processo
                        </th>
                        <th scope="col" className="p-3">
                            Evento
                        </th>
                        <th scope="col" className="p-3">
                            Advogado
                        </th>
                        <th scope="col" className="p-3">
                            Situação
                        </th>
                        <th scope="col" className="p-3">
                            Valor
                        </th>
                        <th scope="col" className="p-3">
                            Detalhes
                        </th>
                    </tr>
                </thead>
                <tbody>
                    {rows.map((row) => (
                        <tr key={`${row.event_id}-${row.category_code}`} className="border-t border-slate-100">
                            <td className="p-3">{row.case_reference}</td>
                            <td className="p-3">Sucumbência · evento {row.event_id}</td>
                            <td className="p-3">{row.member_name ?? 'Escritório'}</td>
                            <td className="p-3">{stageLabel[row.stage] ?? row.stage}</td>
                            <td className="p-3 font-medium">{formatFinanceCents(row.amount_cents)}</td>
                            <td className="p-3">
                                <Link
                                    href={`/erp/juridico/cases/${row.legal_case_id}/honorarios`}
                                    className="underline"
                                >
                                    Abrir Honorários
                                </Link>
                                {row.finance_title_id && (
                                    <span className="ml-2">
                                        ·{' '}
                                        <Link href="/erp/financeiro/titulos?kind=pagar" className="underline">
                                            Título a pagar nº {row.finance_title_id}
                                        </Link>
                                    </span>
                                )}
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}
