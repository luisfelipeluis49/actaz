import { Form, Head } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatIsoDateBR } from '../../../i18n/cases';

type Entry = { id: number; case_title: string; worked_on: string; minutes: number; description: string };

export default function Approvals({ firm, entries }: { firm: { name: string }; entries: Entry[] }) {
    return (
        <ErpLayout firmName={firm.name} title="Aprovação de horas" compact>
            <Head title="Aprovação de horas" />
            <main className="mx-auto w-full max-w-5xl space-y-5 p-4 sm:p-6">
                <h1 className="text-2xl font-semibold">Fila de aprovação</h1>
                <div
                    role="region"
                    aria-label="Horas enviadas para aprovação"
                    tabIndex={0}
                    className="overflow-x-auto rounded-lg border border-slate-200 bg-white"
                >
                    <table className="min-w-[680px] w-full text-left text-sm">
                        <caption className="sr-only">Horas enviadas para aprovação</caption>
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
                                    Ação
                                </th>
                            </tr>
                        </thead>
                        <tbody>
                            {entries.map((entry) => (
                                <tr key={entry.id} className="border-t align-top">
                                    <td className="p-3">{formatIsoDateBR(entry.worked_on)}</td>
                                    <td className="p-3">{entry.case_title}</td>
                                    <td className="p-3">{entry.description}</td>
                                    <td className="p-3">
                                        {Math.floor(entry.minutes / 60)}h{String(entry.minutes % 60).padStart(2, '0')}
                                    </td>
                                    <td className="p-3">
                                        <Form
                                            action={`/erp/horas/${entry.id}/aprovacao`}
                                            method="post"
                                            aria-label={`Aprovar atividade ${entry.id}`}
                                        >
                                            <button className="min-h-12 rounded bg-blue-700 px-3 py-2 font-medium text-white">
                                                Aprovar
                                            </button>
                                        </Form>
                                    </td>
                                </tr>
                            ))}
                            {entries.length === 0 && (
                                <tr>
                                    <td className="p-4 text-slate-600" colSpan={5}>
                                        Não há horas pendentes.
                                    </td>
                                </tr>
                            )}
                        </tbody>
                    </table>
                </div>
            </main>
        </ErpLayout>
    );
}
