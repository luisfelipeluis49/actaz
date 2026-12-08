import { Form, Head, usePage } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';

type Member = { id: number; name: string; vinculo: string };
type Agreement = {
    id: number;
    member_id: number;
    member_name: string;
    vinculo: string;
    firm_bps: number;
    lawyer_bps: number;
    signed_reference: string;
    valid_from: string;
    valid_until: string | null;
};
const input = 'min-h-12 w-full rounded-md border border-slate-300 px-3 py-2 text-base';
const vínculo: Record<string, string> = {
    socio: 'Sócio',
    associado: 'Associado',
    empregado: 'Empregado',
    autonomo: 'Autônomo',
};
export default function SucumbenciaSplits({
    firm,
    members,
    agreements,
}: {
    firm: { name: string };
    members: Member[];
    agreements: Agreement[];
}) {
    const { status } = usePage<{ status?: string }>().props;
    return (
        <ErpLayout firmName={firm.name} title="Rateios de sucumbência">
            <Head title="Rateios de sucumbência — ActaZ" />
            {status && (
                <p role="status" className="mb-4 rounded-md bg-emerald-50 p-3 text-sm">
                    {status}
                </p>
            )}
            <h1 className="mb-6 text-2xl font-semibold">Acordos de rateio e vínculos</h1>
            <section
                aria-labelledby="membership-vinculos"
                className="mb-8 rounded-xl border border-slate-200 bg-white p-5"
            >
                <h2 id="membership-vinculos" className="mb-4 text-lg font-semibold">
                    Vínculo dos membros
                </h2>
                <div className="space-y-3">
                    {members.map((member) => (
                        <Form
                            key={member.id}
                            action={`/erp/financeiro/honorarios-sucumbencia/membros/${member.id}`}
                            method="patch"
                            className="grid items-end gap-3 border-b border-slate-100 pb-3 sm:grid-cols-[1fr_14rem_auto]"
                        >
                            {({ processing }) => (
                                <>
                                    <p className="font-medium">
                                        {member.name}
                                        <span className="ml-2 text-sm font-normal text-slate-600">
                                            {vínculo[member.vinculo]}
                                        </span>
                                    </p>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Atualizar vínculo
                                        <select name="vinculo" defaultValue={member.vinculo} className={input}>
                                            {Object.entries(vínculo).map(([value, label]) => (
                                                <option key={value} value={value}>
                                                    {label}
                                                </option>
                                            ))}
                                        </select>
                                    </label>
                                    <button
                                        disabled={processing}
                                        className="min-h-12 rounded-md border border-slate-300 px-4 py-2 text-sm"
                                    >
                                        Salvar
                                    </button>
                                </>
                            )}
                        </Form>
                    ))}
                </div>
            </section>
            <section aria-labelledby="agreements" className="rounded-xl border border-slate-200 bg-white p-5">
                <h2 id="agreements" className="mb-4 text-lg font-semibold">
                    Acordos assinados
                </h2>
                <div
                    tabIndex={0}
                    role="region"
                    aria-label="Acordos de rateio registrados"
                    className="max-w-full overflow-x-auto rounded-lg border border-slate-200"
                >
                    <table className="min-w-[720px] divide-y divide-slate-200 text-sm">
                        <caption className="sr-only">Acordos de rateio registrados</caption>
                        <thead className="bg-slate-50 text-left text-xs uppercase text-slate-600">
                            <tr>
                                <th scope="col" className="p-3">
                                    Membro
                                </th>
                                <th scope="col" className="p-3">
                                    Vínculo
                                </th>
                                <th scope="col" className="p-3">
                                    Escritório
                                </th>
                                <th scope="col" className="p-3">
                                    Advogado
                                </th>
                                <th scope="col" className="p-3">
                                    Referência assinada
                                </th>
                                <th scope="col" className="p-3">
                                    Vigência
                                </th>
                            </tr>
                        </thead>
                        <tbody>
                            {agreements.map((agreement) => (
                                <tr key={agreement.id} className="border-t border-slate-100">
                                    <th scope="row" className="p-3 text-left">
                                        {agreement.member_name}
                                    </th>
                                    <td className="p-3">{vínculo[agreement.vinculo]}</td>
                                    <td className="p-3">{(agreement.firm_bps / 100).toLocaleString('pt-BR')}%</td>
                                    <td className="p-3">{(agreement.lawyer_bps / 100).toLocaleString('pt-BR')}%</td>
                                    <td className="p-3">{agreement.signed_reference}</td>
                                    <td className="p-3">
                                        {agreement.valid_from} – {agreement.valid_until ?? 'sem término'}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
                <Form
                    action="/erp/financeiro/honorarios-sucumbencia/rateios"
                    method="post"
                    className="mt-6 grid gap-4 border-t border-slate-100 pt-5 sm:grid-cols-2"
                >
                    {({ errors, processing }) => (
                        <>
                            <h3 className="sm:col-span-2 text-base font-semibold">Registrar acordo de rateio</h3>
                            <label className="grid gap-1 text-sm font-medium">
                                Advogado
                                <select name="member_id" required className={input}>
                                    <option value="">Selecione</option>
                                    {members
                                        .filter((member) => ['empregado', 'associado'].includes(member.vinculo))
                                        .map((member) => (
                                            <option key={member.id} value={member.id}>
                                                {member.name} — {vínculo[member.vinculo]}
                                            </option>
                                        ))}
                                </select>
                            </label>
                            <label className="grid gap-1 text-sm font-medium">
                                Percentual do escritório (bps)
                                <input name="firm_bps" type="number" min="0" max="10000" required className={input} />
                            </label>
                            <label className="grid gap-1 text-sm font-medium">
                                Percentual do advogado (bps)
                                <input name="lawyer_bps" type="number" min="0" max="10000" required className={input} />
                            </label>
                            <label className="grid gap-1 text-sm font-medium">
                                Referência assinada
                                <input name="signed_reference" maxLength={120} required className={input} />
                            </label>
                            <label className="grid gap-1 text-sm font-medium">
                                Válido desde
                                <input name="valid_from" type="date" required className={input} />
                            </label>
                            <label className="grid gap-1 text-sm font-medium">
                                Válido até
                                <input name="valid_until" type="date" className={input} />
                            </label>
                            {Object.entries(errors).map(([key, value]) => (
                                <p key={key} role="alert" className="text-sm text-red-700 sm:col-span-2">
                                    {value}
                                </p>
                            ))}
                            <button
                                disabled={processing}
                                className="min-h-12 rounded-md bg-slate-900 px-4 py-3 text-sm font-semibold text-white"
                            >
                                Registrar acordo
                            </button>
                        </>
                    )}
                </Form>
            </section>
        </ErpLayout>
    );
}
