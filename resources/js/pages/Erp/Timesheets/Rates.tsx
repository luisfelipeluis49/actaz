import { Form, Head, Link } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';

type Band = { id: number; code: string; name: string };
type Member = { id: number; name: string; default_hourly_rate_cents: string | null; rate_band_id: number };
type CaseOption = { id: number; title: string };

export default function Rates({
    firm,
    bands,
    members,
    cases,
}: {
    firm: { name: string };
    bands: Band[];
    members: Member[];
    cases: CaseOption[];
}) {
    return (
        <ErpLayout firmName={firm.name} title="Faixas e tarifas" compact>
            <Head title="Faixas e tarifas" />
            <main className="mx-auto w-full max-w-5xl space-y-6 p-4 sm:p-6">
                <header>
                    <h1 className="text-2xl font-semibold">Faixas e tarifas</h1>
                    <p className="mt-1 text-sm text-slate-600">
                        Tarifas em centavos por hora, disponíveis apenas para administradores.
                    </p>
                </header>

                <section
                    aria-labelledby="bands-heading"
                    className="space-y-4 rounded-lg border border-slate-200 bg-white p-5"
                >
                    <div>
                        <h2 id="bands-heading" className="text-lg font-semibold">
                            Faixas de atuação
                        </h2>
                        <p className="text-sm text-slate-600">
                            Os códigos permanecem estáveis para preservar o histórico de aprovações.
                        </p>
                    </div>
                    <div
                        role="region"
                        aria-label="Faixas de atuação"
                        tabIndex={0}
                        className="overflow-x-auto rounded border border-slate-200"
                    >
                        <table className="min-w-[440px] w-full text-left text-sm">
                            <caption className="sr-only">Nomes das faixas de atuação</caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        Código
                                    </th>
                                    <th scope="col" className="p-3">
                                        Nome
                                    </th>
                                    <th scope="col" className="p-3">
                                        Ação
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {bands.map((band) => (
                                    <tr key={band.id} className="border-t">
                                        <td className="p-3">{band.code}</td>
                                        <td colSpan={2} className="p-3">
                                            <Form
                                                action="/erp/horas/tarifas/faixas"
                                                method="post"
                                                aria-label={`Renomear faixa ${band.name}`}
                                                className="flex flex-wrap items-end gap-3"
                                            >
                                                <input type="hidden" name="rate_band_id" value={band.id} />
                                                <label className="min-w-48 flex-1 text-sm">
                                                    Nome da faixa
                                                    <input
                                                        name="name"
                                                        defaultValue={band.name}
                                                        maxLength={100}
                                                        required
                                                        className="mt-1 block min-h-12 w-full rounded border px-3 py-2 text-base"
                                                    />
                                                </label>
                                                <button className="min-h-12 rounded bg-blue-700 px-3 py-2 font-medium text-white">
                                                    Salvar nome
                                                </button>
                                            </Form>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                    <Form
                        action="/erp/horas/tarifas/faixas"
                        method="post"
                        aria-label="Criar faixa de atuação"
                        className="grid gap-3 sm:grid-cols-[1fr_2fr_auto] sm:items-end"
                    >
                        <label className="text-sm">
                            Código
                            <input
                                name="code"
                                maxLength={48}
                                pattern="[a-z0-9_]+"
                                required
                                className="mt-1 block min-h-12 w-full rounded border px-3 py-2 text-base"
                                aria-describedby="band-code-help"
                            />
                            <span id="band-code-help" className="mt-1 block text-xs text-slate-600">
                                Use letras minúsculas, números e sublinhado.
                            </span>
                        </label>
                        <label className="text-sm">
                            Nome da faixa
                            <input
                                name="name"
                                maxLength={100}
                                required
                                className="mt-1 block min-h-12 w-full rounded border px-3 py-2 text-base"
                            />
                        </label>
                        <button className="min-h-12 rounded bg-blue-700 px-4 py-2 font-semibold text-white">
                            Adicionar faixa
                        </button>
                    </Form>
                </section>

                <section aria-labelledby="members-heading" className="space-y-4">
                    <h2 id="members-heading" className="text-lg font-semibold">
                        Faixa e tarifa padrão por integrante
                    </h2>
                    <div
                        role="region"
                        aria-label="Membros e tarifas"
                        tabIndex={0}
                        className="overflow-x-auto rounded-lg border border-slate-200 bg-white"
                    >
                        <table className="min-w-[620px] w-full text-left text-sm">
                            <caption className="sr-only">Faixa e tarifa horária padrão de cada integrante</caption>
                            <thead className="bg-slate-100">
                                <tr>
                                    <th scope="col" className="p-3">
                                        Integrante
                                    </th>
                                    <th scope="col" className="p-3">
                                        Faixa e tarifa padrão (centavos por hora)
                                    </th>
                                </tr>
                            </thead>
                            <tbody>
                                {members.map((member) => (
                                    <tr key={member.id} className="border-t">
                                        <td className="p-3">{member.name}</td>
                                        <td className="p-3">
                                            <Form
                                                action="/erp/horas/tarifas/membros"
                                                method="post"
                                                aria-label={`Atualizar faixa e tarifa de ${member.name}`}
                                                className="flex flex-wrap items-end gap-3"
                                            >
                                                <input type="hidden" name="membership_id" value={member.id} />
                                                <label className="text-sm">
                                                    Faixa
                                                    <select
                                                        name="rate_band_id"
                                                        defaultValue={member.rate_band_id}
                                                        className="mt-1 block min-h-12 rounded border px-2 py-1 text-base"
                                                    >
                                                        {bands.map((band) => (
                                                            <option key={band.id} value={band.id}>
                                                                {band.name}
                                                            </option>
                                                        ))}
                                                    </select>
                                                </label>
                                                <label className="text-sm">
                                                    Centavos por hora
                                                    <input
                                                        name="hourly_rate_cents"
                                                        defaultValue={member.default_hourly_rate_cents ?? ''}
                                                        inputMode="numeric"
                                                        className="mt-1 block min-h-12 w-48 rounded border px-2 py-1 text-base"
                                                    />
                                                </label>
                                                <button className="min-h-12 rounded bg-blue-700 px-3 py-1.5 font-medium text-white">
                                                    Salvar
                                                </button>
                                            </Form>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>

                <section aria-labelledby="cases-heading" className="rounded-lg border border-slate-200 bg-white p-5">
                    <h2 id="cases-heading" className="text-lg font-semibold">
                        Configuração de cobrança por processo
                    </h2>
                    {cases.length ? (
                        <ul className="mt-3 divide-y">
                            {cases.map((legalCase) => (
                                <li key={legalCase.id} className="py-2">
                                    <Link
                                        className="text-blue-700 underline"
                                        href={`/erp/horas/processos/${legalCase.id}/configuracao`}
                                    >
                                        {legalCase.title}
                                    </Link>
                                </li>
                            ))}
                        </ul>
                    ) : (
                        <p className="mt-2 text-sm text-slate-600">Nenhum processo visível para configurar.</p>
                    )}
                </section>
            </main>
        </ErpLayout>
    );
}
