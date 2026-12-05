import { Head, Link, usePage, Form } from '@inertiajs/react';
import ErpLayout from '../../../../layouts/ErpLayout';
import { formatFinanceCents } from '../../../../i18n/finance-money';

type Agreement = {
    id: number;
    version: number;
    fee_kind: string;
    amount_cents: string | null;
    success_bps: number | null;
    minimum_cents: string | null;
    contract_reference: string | null;
    contract_reference_date: string | null;
    contract_filed_on: string | null;
    has_retention_clause: boolean;
    effective_on: string;
    supersedes_id: number | null;
};
type Event = {
    event: {
        id: number;
        event_kind: string;
        amount_cents: string;
        stage: string;
        recognition_on: string;
        case_reference: string;
        receivable_title_id: number | null;
        settlement_id: number | null;
        titles: {
            id: number;
            finance_title_id: number;
            owner_kind: string;
            category_code: string;
            amount_cents: string;
            status: string;
            paid_cents: string;
            supersedes_id: number | null;
            is_current: boolean;
        }[];
    };
    history: {
        id: number;
        from_stage: string | null;
        to_stage: string;
        transitioned_on: string;
        evidence_reference: string | null;
    }[];
};
type Reciprocal = {
    id: number;
    event_id: number;
    amount_cents: string;
    recorded_on: string;
    client_name: string;
    case_reference: string;
};
type Destaque = {
    id: number;
    agreement_id: number;
    event_id: number | null;
    status: string;
    lifting_reference: string;
    ended_mandate_confirmed: boolean;
    ended_mandate: boolean;
    issuance_already_recorded: boolean;
    issuance_already_recorded_confirmed: boolean;
};
type Props = {
    firm: { name: string };
    legal_case: {
        id: number;
        title: string;
        case_number: string | null;
        is_sealed: boolean;
        status: string;
        contact_id: number | null;
    };
    agreements: Agreement[];
    events: Event[];
    reciprocal: Reciprocal[];
    destaque_requests: Destaque[];
    members: { id: number; name: string; vinculo: string }[];
    accounts: { id: number; name: string; active: boolean }[];
    can_manage: boolean;
    can_cancel: boolean;
};

const input = 'min-h-12 w-full rounded-md border border-slate-300 px-3 py-2 text-base';
const kinds: Record<string, string> = {
    contratual_fixo: 'Contratual fixo',
    contratual_mensal: 'Contratual mensal',
    exito: 'Êxito',
    hora: 'Por hora',
};
const stages: Record<string, string> = {
    previsao_condicional: 'Previsão condicional',
    a_receber: 'A receber',
    receita_realizada: 'Receita realizada',
    cancelado: 'Cancelado',
};
const datePt = (date: string) => {
    const [y, m, d] = date.slice(0, 10).split('-');
    return `${d}/${m}/${y}`;
};

function Money({ cents }: { cents: string }) {
    return <>{formatFinanceCents(cents)}</>;
}

function TableRegion({ title, children }: { title: string; children: React.ReactNode }) {
    return (
        <div
            tabIndex={0}
            role="region"
            aria-label={title}
            className="max-w-full overflow-x-auto rounded-lg border border-slate-200 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
        >
            {children}
        </div>
    );
}

export default function Fees({
    firm,
    legal_case,
    agreements,
    events,
    reciprocal,
    destaque_requests,
    members,
    can_manage,
    can_cancel,
}: Props) {
    const { status } = usePage<{ status?: string }>().props;
    return (
        <ErpLayout firmName={firm.name} title="Honorários do processo">
            <Head title={`Honorários — ${legal_case.is_sealed ? 'Processo restrito' : legal_case.title}`} />
            {status && (
                <p role="status" className="mb-4 rounded-md bg-emerald-50 p-3 text-sm text-emerald-900">
                    {status}
                </p>
            )}
            <header className="mb-6 flex flex-wrap items-center justify-between gap-3">
                <div>
                    <p className="text-sm text-slate-600">
                        {legal_case.is_sealed ? 'Processo restrito' : legal_case.title}
                    </p>
                    <h1 className="text-2xl font-semibold text-slate-950">Honorários</h1>
                </div>
                <Link
                    href={`/erp/juridico/cases/${legal_case.id}`}
                    className="min-h-12 rounded-md border border-slate-300 px-4 py-3 text-sm focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                >
                    Voltar ao processo
                </Link>
            </header>
            <nav aria-label="Abas do processo" className="mb-6 flex gap-2 overflow-x-auto border-b border-slate-200">
                <Link
                    href={`/erp/juridico/cases/${legal_case.id}`}
                    className="whitespace-nowrap px-4 py-3 text-sm text-slate-600"
                >
                    Processo
                </Link>
                <Link
                    href={`/erp/juridico/cases/${legal_case.id}/honorarios`}
                    aria-current="page"
                    className="whitespace-nowrap border-b-2 border-slate-900 px-4 py-3 text-sm font-semibold"
                >
                    Honorários
                </Link>
            </nav>
            <div className="space-y-8">
                <section aria-labelledby="agreements-title" className="rounded-xl border border-slate-200 bg-white p-5">
                    <h2 id="agreements-title" className="mb-4 text-lg font-semibold">
                        Acordos e histórico de versões
                    </h2>
                    {agreements.length === 0 ? (
                        <p className="mb-4 text-sm text-slate-600">Nenhum acordo cadastrado.</p>
                    ) : (
                        <TableRegion title="Histórico de acordos de honorários">
                            <table className="min-w-[760px] divide-y divide-slate-200 text-sm">
                                <caption className="sr-only">Versões dos acordos de honorários</caption>
                                <thead className="bg-slate-50 text-left text-xs uppercase tracking-wide text-slate-600">
                                    <tr>
                                        <th scope="col" className="p-3">
                                            Versão
                                        </th>
                                        <th scope="col" className="p-3">
                                            Tipo
                                        </th>
                                        <th scope="col" className="p-3">
                                            Valor / percentual
                                        </th>
                                        <th scope="col" className="p-3">
                                            Referência assinada
                                        </th>
                                        <th scope="col" className="p-3">
                                            Juntado aos autos
                                        </th>
                                        <th scope="col" className="p-3">
                                            Vigência
                                        </th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-slate-100">
                                    {agreements.map((agreement) => (
                                        <tr key={agreement.id}>
                                            <th scope="row" className="p-3 text-left">
                                                v{agreement.version}
                                            </th>
                                            <td className="p-3">{kinds[agreement.fee_kind] ?? agreement.fee_kind}</td>
                                            <td className="p-3">
                                                {agreement.amount_cents ? (
                                                    <Money cents={agreement.amount_cents} />
                                                ) : agreement.success_bps !== null ? (
                                                    `${(agreement.success_bps / 100).toLocaleString('pt-BR')}%`
                                                ) : (
                                                    'Configuração por hora'
                                                )}
                                            </td>
                                            <td className="p-3">
                                                {agreement.contract_reference
                                                    ? `${agreement.contract_reference} (${agreement.contract_reference_date ? datePt(agreement.contract_reference_date) : 'sem data'})`
                                                    : 'Não informado'}
                                            </td>
                                            <td className="p-3">
                                                {agreement.contract_filed_on
                                                    ? datePt(agreement.contract_filed_on)
                                                    : 'Não informado'}
                                            </td>
                                            <td className="p-3">{datePt(agreement.effective_on)}</td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </TableRegion>
                    )}
                    {agreements.some((agreement) => agreement.has_retention_clause) && (
                        <p className="mt-3 text-sm text-slate-700">
                            Há cláusula de retenção registrada no acordo. A consulta pela integração de valores de
                            clientes está disponível para o fluxo #134.
                        </p>
                    )}
                    {can_manage && (
                        <Form
                            action={`/erp/juridico/cases/${legal_case.id}/honorarios/acordos`}
                            method="post"
                            className="mt-6 grid gap-4 border-t border-slate-100 pt-5 sm:grid-cols-2"
                        >
                            {({ errors, processing }) => (
                                <>
                                    <h3 className="sm:col-span-2 text-base font-semibold">Nova versão do acordo</h3>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Tipo de honorário
                                        <select name="fee_kind" required className={input}>
                                            <option value="contratual_fixo">Contratual fixo</option>
                                            <option value="contratual_mensal">Contratual mensal</option>
                                            <option value="exito">Êxito</option>
                                            <option value="hora">Por hora (#43)</option>
                                        </select>
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Valor em reais
                                        <input
                                            className={input}
                                            name="amount_brl"
                                            inputMode="decimal"
                                            placeholder="0,00"
                                        />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Percentual de êxito (bps)
                                        <input className={input} name="success_bps" type="number" min="1" max="10000" />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Mínimo do êxito em reais
                                        <input
                                            className={input}
                                            name="minimum_brl"
                                            inputMode="decimal"
                                            placeholder="0,00"
                                        />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Configuração horária
                                        <input className={input} name="hourly_config_id" type="number" min="1" />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Referência do contrato assinado
                                        <input className={input} name="contract_reference" maxLength={120} />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Data da referência
                                        <input className={input} name="contract_reference_date" type="date" />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Data de juntada aos autos
                                        <input className={input} name="contract_filed_on" type="date" />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium sm:col-span-2">
                                        Cláusula de retenção (até 500 caracteres)
                                        <textarea className={input} name="retention_clause" maxLength={500} rows={3} />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Vigente desde
                                        <input className={input} name="effective_on" type="date" required />
                                    </label>
                                    {Object.entries(errors).map(([key, value]) => (
                                        <p key={key} role="alert" className="text-sm text-red-700 sm:col-span-2">
                                            {value}
                                        </p>
                                    ))}
                                    <button
                                        disabled={processing}
                                        className="min-h-12 rounded-md bg-slate-900 px-4 py-3 text-sm font-semibold text-white disabled:opacity-50"
                                    >
                                        Salvar nova versão
                                    </button>
                                </>
                            )}
                        </Form>
                    )}
                </section>

                <section aria-labelledby="events-title" className="rounded-xl border border-slate-200 bg-white p-5">
                    <h2 id="events-title" className="mb-4 text-lg font-semibold">
                        Eventos de honorários
                    </h2>
                    {events.length === 0 ? (
                        <p className="mb-4 text-sm text-slate-600">Nenhum evento registrado.</p>
                    ) : (
                        <div className="space-y-4">
                            {events.map(({ event, history }) => (
                                <article key={event.id} className="rounded-lg border border-slate-200 p-4">
                                    <div className="flex flex-wrap items-center justify-between gap-2">
                                        <h3 className="font-semibold">
                                            {event.event_kind === 'sucumbencia'
                                                ? 'Sucumbência'
                                                : event.event_kind === 'exito'
                                                  ? 'Honorários de êxito'
                                                  : 'Honorários contratuais'}
                                        </h3>
                                        <span className="text-sm font-medium">
                                            {stages[event.stage]} · <Money cents={event.amount_cents} />
                                        </span>
                                    </div>
                                    <p className="mt-1 text-sm text-slate-600">
                                        Processo: {event.case_reference} · Reconhecido em {datePt(event.recognition_on)}
                                        {event.receivable_title_id ? ` · Título ${event.receivable_title_id}` : ''}
                                    </p>
                                    <ol
                                        aria-label="Histórico das etapas"
                                        className="mt-3 space-y-1 border-l-2 border-slate-200 pl-4 text-sm"
                                    >
                                        {history.map((step) => (
                                            <li key={step.id}>
                                                {step.from_stage
                                                    ? `${stages[step.from_stage] ?? step.from_stage} → `
                                                    : ''}
                                                {stages[step.to_stage] ?? step.to_stage} ·{' '}
                                                {datePt(step.transitioned_on)}
                                                {step.evidence_reference ? ` · ${step.evidence_reference}` : ''}
                                            </li>
                                        ))}
                                    </ol>
                                    {event.titles.length > 0 && (
                                        <TableRegion title={`Títulos do evento ${event.id}`}>
                                            <table className="w-full min-w-[42rem] text-left text-sm">
                                                <caption className="sr-only">
                                                    Títulos vinculados ao evento de honorários {event.id}
                                                </caption>
                                                <thead className="bg-slate-50 text-xs uppercase text-slate-600">
                                                    <tr>
                                                        <th scope="col" className="px-3 py-2">
                                                            Título
                                                        </th>
                                                        <th scope="col" className="px-3 py-2">
                                                            Destinação
                                                        </th>
                                                        <th scope="col" className="px-3 py-2">
                                                            Valor
                                                        </th>
                                                        <th scope="col" className="px-3 py-2">
                                                            Recebido
                                                        </th>
                                                        <th scope="col" className="px-3 py-2">
                                                            Situação
                                                        </th>
                                                    </tr>
                                                </thead>
                                                <tbody>
                                                    {event.titles
                                                        .filter((title) => title.is_current)
                                                        .map((title) => (
                                                            <tr key={title.id} className="border-t border-slate-200">
                                                                <td className="px-3 py-2">
                                                                    <Link
                                                                        className="font-medium underline"
                                                                        href="/erp/financeiro/titulos?kind=receber"
                                                                    >
                                                                        {title.finance_title_id}
                                                                    </Link>
                                                                </td>
                                                                <td className="px-3 py-2">
                                                                    {title.category_code === 'honorarios_sucumbencia'
                                                                        ? 'Receita do escritório'
                                                                        : title.category_code ===
                                                                            'sucumbencia_devida_advogado'
                                                                          ? 'Devido ao advogado'
                                                                          : title.category_code ===
                                                                              'sucumbencia_pendente_rateio'
                                                                            ? 'Pendente de rateio'
                                                                            : title.category_code === 'honorarios_exito'
                                                                              ? 'Honorários de êxito'
                                                                              : 'Honorários contratuais'}
                                                                </td>
                                                                <td className="px-3 py-2">
                                                                    <Money cents={title.amount_cents} />
                                                                </td>
                                                                <td className="px-3 py-2">
                                                                    <Money cents={title.paid_cents} />
                                                                </td>
                                                                <td className="px-3 py-2">
                                                                    {title.status === 'quitado'
                                                                        ? 'Quitado'
                                                                        : title.status === 'parcial'
                                                                          ? 'Parcial'
                                                                          : title.status === 'cancelado'
                                                                            ? 'Cancelado'
                                                                            : 'Em aberto'}
                                                                </td>
                                                            </tr>
                                                        ))}
                                                </tbody>
                                            </table>
                                        </TableRegion>
                                    )}
                                    {event.stage === 'a_receber' && (
                                        <p className="mt-3 text-sm text-slate-600">
                                            Baixe cada título em{' '}
                                            <Link
                                                className="font-medium underline"
                                                href="/erp/financeiro/titulos?kind=receber"
                                            >
                                                Financeiro · Títulos a receber
                                            </Link>
                                            . O evento será realizado quando todos estiverem quitados.
                                        </p>
                                    )}
                                    {can_manage && event.stage === 'previsao_condicional' && (
                                        <TransitionForm caseId={legal_case.id} eventId={event.id} stage="a_receber" />
                                    )}
                                    {can_manage &&
                                        event.stage === 'receita_realizada' &&
                                        event.titles.some(
                                            (title) =>
                                                title.is_current &&
                                                title.category_code === 'sucumbencia_pendente_rateio' &&
                                                title.status === 'quitado',
                                        ) && (
                                            <Form
                                                action={`/erp/juridico/cases/${legal_case.id}/honorarios/eventos/${event.id}/reclassificacao`}
                                                method="post"
                                                className="mt-4 rounded-md border border-amber-300 bg-amber-50 p-3"
                                            >
                                                {({ errors, processing }) => (
                                                    <>
                                                        <p className="mb-2 text-sm text-amber-950">
                                                            Há um valor quitado pendente de rateio. Tente a
                                                            reclassificação após registrar o acordo.
                                                        </p>
                                                        {Object.entries(errors).map(([key, value]) => (
                                                            <p
                                                                key={key}
                                                                role="alert"
                                                                className="mb-2 text-sm text-red-700"
                                                            >
                                                                {value}
                                                            </p>
                                                        ))}
                                                        <button
                                                            disabled={processing}
                                                            className="min-h-11 rounded-md border border-amber-700 px-3 py-2 text-sm font-semibold"
                                                        >
                                                            Reclassificar sucumbência
                                                        </button>
                                                    </>
                                                )}
                                            </Form>
                                        )}
                                    {can_cancel && ['previsao_condicional', 'a_receber'].includes(event.stage) && (
                                        <CancelEventForm caseId={legal_case.id} eventId={event.id} />
                                    )}
                                </article>
                            ))}
                        </div>
                    )}
                    {can_manage && (
                        <Form
                            action={`/erp/juridico/cases/${legal_case.id}/honorarios/eventos`}
                            method="post"
                            className="mt-6 grid gap-4 border-t border-slate-100 pt-5 sm:grid-cols-2"
                        >
                            {({ errors, processing }) => (
                                <>
                                    <h3 className="sm:col-span-2 text-base font-semibold">
                                        Registrar previsão condicional
                                    </h3>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Natureza
                                        <select name="kind" required className={input}>
                                            <option value="contratual">Contratual</option>
                                            <option value="exito">Êxito</option>
                                            <option value="sucumbencia">Sucumbência</option>
                                        </select>
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Valor em reais
                                        <input
                                            className={input}
                                            name="amount_brl"
                                            inputMode="decimal"
                                            required
                                            placeholder="0,00"
                                        />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Acordo relacionado
                                        <select name="agreement_id" className={input}>
                                            <option value="">Sem acordo vinculado</option>
                                            {agreements.map((agreement) => (
                                                <option key={agreement.id} value={agreement.id}>
                                                    Versão {agreement.version} — {kinds[agreement.fee_kind]}
                                                </option>
                                            ))}
                                        </select>
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Parte adversa (ID do contato)
                                        <input className={input} name="opposing_contact_id" type="number" min="1" />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Advogado responsável
                                        <select name="responsible_membership_id" className={input}>
                                            <option value="">Sem responsável definido</option>
                                            {members.map((member) => (
                                                <option key={member.id} value={member.id}>
                                                    {member.name} — {member.vinculo}
                                                </option>
                                            ))}
                                        </select>
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Data da decisão ou acordo
                                        <input className={input} name="recognition_on" type="date" required />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium sm:col-span-2">
                                        Referência da evidência (até 120 caracteres)
                                        <input className={input} name="evidence_reference" maxLength={120} />
                                    </label>
                                    {Object.entries(errors).map(([key, value]) => (
                                        <p key={key} role="alert" className="text-sm text-red-700 sm:col-span-2">
                                            {value}
                                        </p>
                                    ))}
                                    <button
                                        disabled={processing}
                                        className="min-h-12 rounded-md bg-slate-900 px-4 py-3 text-sm font-semibold text-white disabled:opacity-50"
                                    >
                                        Registrar previsão
                                    </button>
                                </>
                            )}
                        </Form>
                    )}
                </section>

                <section aria-labelledby="reciprocal-title" className="rounded-xl border border-slate-200 bg-white p-5">
                    <h2 id="reciprocal-title" className="mb-2 text-lg font-semibold">
                        Sucumbência recíproca
                    </h2>
                    <p className="mb-4 text-sm text-slate-600">
                        Os valores da sociedade e do cliente ficam em registros separados. O sistema não compensa nem
                        liquida um valor pelo outro.
                    </p>
                    {reciprocal.length > 0 && (
                        <TableRegion title="Itens independentes da sucumbência recíproca">
                            <table className="min-w-[680px] divide-y divide-slate-200 text-sm">
                                <caption className="sr-only">Itens independentes da sucumbência recíproca</caption>
                                <thead className="bg-slate-50 text-left text-xs uppercase text-slate-600">
                                    <tr>
                                        <th scope="col" className="p-3">
                                            Evento
                                        </th>
                                        <th scope="col" className="p-3">
                                            Recebível da parte adversa
                                        </th>
                                        <th scope="col" className="p-3">
                                            Obrigação informativa do cliente
                                        </th>
                                        <th scope="col" className="p-3">
                                            Data
                                        </th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {reciprocal.map((item) => (
                                        <tr key={item.id}>
                                            <th scope="row" className="p-3 text-left">
                                                {item.case_reference} · evento {item.event_id}
                                            </th>
                                            <td className="p-3">
                                                <Money
                                                    cents={
                                                        events.find(({ event }) => event.id === item.event_id)?.event
                                                            .amount_cents ?? '0'
                                                    }
                                                />
                                            </td>
                                            <td className="p-3">
                                                <Money cents={item.amount_cents} /> · {item.client_name}
                                            </td>
                                            <td className="p-3">{datePt(item.recorded_on)}</td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </TableRegion>
                    )}
                    {can_manage && (
                        <Form
                            action={`/erp/juridico/cases/${legal_case.id}/honorarios/sucumbencia-reciproca`}
                            method="post"
                            className="mt-5 grid gap-4 border-t border-slate-100 pt-5 sm:grid-cols-2"
                        >
                            {({ errors, processing }) => (
                                <>
                                    <h3 className="sm:col-span-2 text-base font-semibold">Registrar os dois itens</h3>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Contato da parte adversa (ID)
                                        <input
                                            name="opposing_contact_id"
                                            type="number"
                                            min="1"
                                            required
                                            className={input}
                                        />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Sucumbência devida à sociedade
                                        <input
                                            name="amount_to_firm_brl"
                                            inputMode="decimal"
                                            required
                                            className={input}
                                            placeholder="0,00"
                                        />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Obrigação informativa do cliente
                                        <input
                                            name="amount_from_client_brl"
                                            inputMode="decimal"
                                            required
                                            className={input}
                                            placeholder="0,00"
                                        />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Data do registro
                                        <input name="recorded_on" type="date" required className={input} />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium sm:col-span-2">
                                        Referência da evidência
                                        <input name="evidence_reference" maxLength={120} className={input} />
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium sm:col-span-2">
                                        Advogado responsável pela sucumbência
                                        <select name="responsible_membership_id" className={input} defaultValue="">
                                            <option value="">Responsável indicado no processo</option>
                                            {members.map((member) => (
                                                <option key={member.id} value={member.id}>
                                                    {member.name} · {member.vinculo}
                                                </option>
                                            ))}
                                        </select>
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
                                        Registrar sem compensar
                                    </button>
                                </>
                            )}
                        </Form>
                    )}
                </section>

                <section aria-labelledby="destaque-title" className="rounded-xl border border-slate-200 bg-white p-5">
                    <h2 id="destaque-title" className="mb-2 text-lg font-semibold">
                        Pedidos de destaque de honorários
                    </h2>
                    <p className="mb-4 text-sm text-slate-600">
                        O pedido precisa ser preparado antes da expedição do levantamento, RPV ou precatório.
                    </p>
                    {destaque_requests.map((request) => (
                        <article key={request.id} className="mb-4 rounded-lg border border-slate-200 p-4">
                            <h3 className="font-semibold">
                                Pedido {request.id} · {request.status.replaceAll('_', ' ')}
                            </h3>
                            <p className="mt-1 text-sm text-slate-600">
                                Referência: {request.lifting_reference}
                                {request.event_id ? ` · Evento ${request.event_id}` : ''}
                            </p>
                            {can_manage && request.status === 'rascunho' && (
                                <Form
                                    action={`/erp/juridico/cases/${legal_case.id}/honorarios/destaques/${request.id}/pronto`}
                                    method="post"
                                    className="mt-3 flex flex-wrap items-center gap-3"
                                >
                                    {({ errors, processing }) => (
                                        <>
                                            {request.ended_mandate && (
                                                <div className="w-full rounded-md border border-amber-300 bg-amber-50 p-3 text-sm text-amber-950">
                                                    O mandato tem data de encerramento registrada ou o processo está encerrado. Uma medida autônoma
                                                    pode ser necessária.
                                                </div>
                                            )}
                                            {request.issuance_already_recorded && (
                                                <div className="w-full rounded-md border border-amber-300 bg-amber-50 p-3 text-sm text-amber-950">
                                                    Já há emissão registrada para este evento; o pedido deveria ser
                                                    preparado antes da expedição.
                                                </div>
                                            )}
                                            {request.ended_mandate && (
                                                <label className="flex min-h-12 items-center gap-2 text-sm">
                                                    <input
                                                        type="checkbox"
                                                        name="confirm_ended_mandate"
                                                        value="true"
                                                        className="size-5 accent-slate-900"
                                                    />
                                                    Confirmo ciência do encerramento do mandato e da possível
                                                    necessidade de medida autônoma
                                                </label>
                                            )}
                                            {Object.entries(errors).map(([key, value]) => (
                                                <span key={key} role="alert" className="text-sm text-red-700">
                                                    {value}
                                                </span>
                                            ))}
                                            <button
                                                disabled={processing}
                                                className="min-h-12 rounded-md border border-slate-300 px-4 py-2 text-sm"
                                            >
                                                Preparar para protocolo
                                            </button>
                                        </>
                                    )}
                                </Form>
                            )}
                            {can_manage && request.status === 'pronto_para_protocolo' && (
                                <Form
                                    action={`/erp/juridico/cases/${legal_case.id}/honorarios/destaques/${request.id}/protocolo`}
                                    method="post"
                                    className="mt-3"
                                >
                                    {({ errors, processing }) => (
                                        <div className="grid gap-3">
                                            {request.ended_mandate && (
                                                <div className="rounded-md border border-amber-300 bg-amber-50 p-3 text-sm text-amber-950">
                                                    O mandato tem data de encerramento registrada ou o processo está encerrado. Confirme antes de
                                                    registrar o protocolo.
                                                </div>
                                            )}
                                            {request.issuance_already_recorded && (
                                                <div className="rounded-md border border-amber-300 bg-amber-50 p-3 text-sm text-amber-950">
                                                    A emissão foi registrada desde que o pedido ficou pronto. Confirme
                                                    que revisou a possibilidade de protocolo anterior à expedição.
                                                </div>
                                            )}
                                            {request.ended_mandate && (
                                                <label className="flex min-h-12 items-center gap-2 text-sm">
                                                    <input
                                                        type="checkbox"
                                                        name="confirm_ended_mandate"
                                                        value="true"
                                                        className="size-5 accent-slate-900"
                                                    />
                                                    Confirmo ciência do encerramento do mandato
                                                </label>
                                            )}
                                            {request.issuance_already_recorded && (
                                                <label className="flex min-h-12 items-center gap-2 text-sm">
                                                    <input
                                                        type="checkbox"
                                                        name="confirm_issuance_already_recorded"
                                                        value="true"
                                                        className="size-5 accent-slate-900"
                                                    />
                                                    Confirmo que revisei a emissão já registrada
                                                </label>
                                            )}
                                            {Object.entries(errors).map(([key, value]) => (
                                                <p key={key} role="alert" className="text-sm text-red-700">
                                                    {value}
                                                </p>
                                            ))}
                                            <button
                                                disabled={processing}
                                                className="min-h-12 rounded-md border border-slate-300 px-4 py-2 text-sm"
                                            >
                                                Registrar protocolo
                                            </button>
                                        </div>
                                    )}
                                </Form>
                            )}
                        </article>
                    ))}
                    {can_manage && (
                        <Form
                            action={`/erp/juridico/cases/${legal_case.id}/honorarios/destaques`}
                            method="post"
                            className="grid gap-4 border-t border-slate-100 pt-5 sm:grid-cols-2"
                        >
                            {({ errors, processing }) => (
                                <>
                                    <h3 className="sm:col-span-2 text-base font-semibold">Novo pedido em rascunho</h3>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Acordo escrito
                                        <select name="agreement_id" required className={input}>
                                            <option value="">Selecione</option>
                                            {agreements.map((agreement) => (
                                                <option key={agreement.id} value={agreement.id}>
                                                    Versão {agreement.version}
                                                </option>
                                            ))}
                                        </select>
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium">
                                        Evento do levantamento
                                        <select name="event_id" required className={input}>
                                            <option value="">Selecione</option>
                                            {events.map(({ event }) => (
                                                <option key={event.id} value={event.id}>
                                                    Evento {event.id} · {event.event_kind}
                                                </option>
                                            ))}
                                        </select>
                                    </label>
                                    <label className="grid gap-1 text-sm font-medium sm:col-span-2">
                                        Referência do levantamento / RPV / precatório
                                        <input name="lifting_reference" maxLength={120} required className={input} />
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
                                        Criar rascunho
                                    </button>
                                </>
                            )}
                        </Form>
                    )}
                </section>
            </div>
        </ErpLayout>
    );
}

function TransitionForm({ caseId, eventId, stage }: { caseId: number; eventId: number; stage: 'a_receber' }) {
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/honorarios/eventos/${eventId}/transicoes`}
            method="post"
            className="mt-4 grid gap-3 rounded-md bg-slate-50 p-3 sm:grid-cols-2"
        >
            {({ errors, processing }) => (
                <>
                    <input type="hidden" name="stage" value={stage} />
                    <label className="grid gap-1 text-sm font-medium">
                        Data da expedição / liquidação
                        <input name="transitioned_on" type="date" required className={input} />
                    </label>
                    <label className="grid gap-1 text-sm font-medium">
                        Referência da evidência
                        <input name="evidence_reference" maxLength={120} className={input} />
                    </label>
                    {Object.entries(errors).map(([key, value]) => (
                        <p key={key} role="alert" className="text-sm text-red-700 sm:col-span-2">
                            {value}
                        </p>
                    ))}
                    <button
                        disabled={processing}
                        className="min-h-12 rounded-md border border-slate-300 bg-white px-4 py-3 text-sm font-semibold"
                    >
                        Avançar para {stages[stage]}
                    </button>
                </>
            )}
        </Form>
    );
}

function CancelEventForm({ caseId, eventId }: { caseId: number; eventId: number }) {
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/honorarios/eventos/${eventId}/transicoes`}
            method="post"
            className="mt-3 grid gap-3 rounded-md border border-red-200 bg-red-50 p-3 sm:grid-cols-2"
        >
            {({ errors, processing }) => (
                <>
                    <input type="hidden" name="stage" value="cancelado" />
                    <label className="grid gap-1 text-sm font-medium sm:col-span-2">
                        Motivo administrativo do cancelamento
                        <input name="cancel_reason" maxLength={160} required className={input} />
                    </label>
                    <label className="grid gap-1 text-sm font-medium">
                        Data do cancelamento
                        <input name="transitioned_on" type="date" required className={input} />
                    </label>
                    <input type="hidden" name="evidence_reference" value="" />
                    {Object.entries(errors).map(([key, value]) => (
                        <p key={key} role="alert" className="text-sm text-red-700 sm:col-span-2">
                            {value}
                        </p>
                    ))}
                    <button
                        disabled={processing}
                        className="min-h-12 rounded-md border border-red-300 px-4 py-2 text-sm font-semibold text-red-800"
                    >
                        Cancelar evento
                    </button>
                </>
            )}
        </Form>
    );
}
