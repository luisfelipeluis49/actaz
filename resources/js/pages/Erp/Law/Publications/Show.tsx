import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { useEffect, useState, type FormEvent, type ReactNode } from 'react';
import CalculationTrail, {
    formatPlainDateBR,
    type Calculation,
} from '../../../../components/deadlines/CalculationTrail';
import { formatDateBR } from '../../../../i18n/pt-BR';
import {
    labelFor,
    matchReasonLabels,
    mediumLabels,
    publicationStatusLabels,
    sourceLabels,
} from '../../../../i18n/publications';
import { publicationReviewStrings } from '../../../../components/deadlines/PublicationReviews';
import ErpLayout from '../../../../layouts/ErpLayout';

interface PublicationView {
    id: number;
    source: string;
    source_id: string;
    source_url: string | null;
    tribunal: string;
    court_unit: string | null;
    case_number: string | null;
    court_ref: string | null;
    communication_type: string | null;
    document_type: string | null;
    procedural_class: string | null;
    medium: string | null;
    availability_date: string;
    publication_date: string | null;
    publication_rule_version: string | null;
    status: string;
    match_reason: string | null;
    dismissed_reason: string | null;
    cancelled: boolean;
    cancelled_on: string | null;
    cancellation_reason: string | null;
    first_seen_at: string;
    last_seen_at: string;
    revisions: number;
    text: string;
    lawyers: { name: string; oab: string | null }[];
}

interface CaseSummary {
    id: number;
    title: string;
    case_number: string | null;
}

interface Props {
    firm: { id: number; name: string };
    publication: PublicationView;
    linked_case: CaseSummary | null;
    cases: CaseSummary[];
    suggested_user: { id: number; name: string } | null;
    deadlines: { id: number; title: string; fatal_deadline: string; completed: boolean; cancelled: boolean }[];
    members: { id: number; name: string }[];
    can_manage: boolean;
    can_create_deadline: boolean;
}

type Preview =
    | { ready: false }
    | { ready: true; error: string }
    | { ready: true; court_ref: string | null; calculation: Calculation };

const UNITS: Record<string, { value: string; label: string }[]> = {
    procedural: [{ value: 'business_days', label: 'Dias úteis' }],
    substantive: [
        { value: 'days', label: 'Dias corridos' },
        { value: 'months', label: 'Meses' },
        { value: 'years', label: 'Anos' },
    ],
};

const DOUBLING = [
    { value: '', label: 'Sem prazo em dobro' },
    { value: 'public_prosecutor', label: 'Ministério Público (Art. 180 CPC)' },
    { value: 'public_treasury', label: 'Fazenda Pública (Art. 183 CPC)' },
    { value: 'public_defender', label: 'Defensoria Pública (Art. 186 CPC)' },
    { value: 'co_parties_distinct_counsel', label: 'Litisconsortes com procuradores distintos (Art. 229 CPC)' },
];

const inputClass =
    'mt-1 block w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-sm focus-visible:outline-2 focus-visible:outline-indigo-600 aria-[invalid=true]:border-red-500';
const buttonClass =
    'rounded-md bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-60 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600';

function Field({ id, label, error, children }: { id: string; label: string; error?: string; children: ReactNode }) {
    return (
        <div>
            <label htmlFor={id} className="block text-sm font-medium text-slate-700">
                {label}
            </label>
            {children}
            {error && (
                <p id={`${id}-error`} className="mt-1 text-sm text-red-700">
                    {error}
                </p>
            )}
        </div>
    );
}

function errorProps(id: string, error?: string) {
    return { 'aria-invalid': Boolean(error), 'aria-describedby': error ? `${id}-error` : undefined };
}

function Card({ id, title, children }: { id: string; title: string; children: ReactNode }) {
    return (
        <section aria-labelledby={id} className="rounded-xl border border-slate-200 bg-white p-6">
            <h2 id={id} className="mb-4 text-base font-semibold text-slate-900">
                {title}
            </h2>
            {children}
        </section>
    );
}

function Detail({ term, children }: { term: string; children: ReactNode }) {
    return (
        <div>
            <dt className="text-xs font-medium uppercase tracking-wider text-slate-500">{term}</dt>
            <dd className="mt-0.5 text-sm text-slate-900">{children}</dd>
        </div>
    );
}

export default function PublicationsShow({
    firm,
    publication,
    linked_case,
    cases,
    suggested_user,
    deadlines,
    members,
    can_manage,
    can_create_deadline,
}: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;
    const base = `/erp/juridico/publicacoes/${publication.id}`;
    const pending = publication.status === 'matched' || publication.status === 'unmatched';

    return (
        <ErpLayout firmName={firm.name} title="Publicação">
            <Head title="Publicação — ActaZ" />

            <div className="mb-4">
                <Link href="/erp/juridico/publicacoes" className="text-sm text-indigo-700 hover:underline">
                    ‹ Voltar às publicações
                </Link>
            </div>

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            {publication.cancelled && (
                <div
                    role="alert"
                    className="mb-4 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-800"
                >
                    <strong>Publicação cancelada na fonte</strong>
                    {publication.cancelled_on && <> em {formatPlainDateBR(publication.cancelled_on)}</>}
                    {publication.cancellation_reason && <>: {publication.cancellation_reason}</>}.{' '}
                    {publicationReviewStrings.cancelledBanner}
                </div>
            )}

            <div className="grid gap-6 lg:grid-cols-3">
                <div className="space-y-6 lg:col-span-2">
                    <Card id="details-title" title="Dados da comunicação">
                        <dl className="grid gap-4 sm:grid-cols-2">
                            <Detail term="Disponibilização">{formatPlainDateBR(publication.availability_date)}</Detail>
                            <Detail term="Publicação (calculada)">
                                {publication.publication_date
                                    ? `${formatPlainDateBR(publication.publication_date)} — Art. 224, §2º, CPC`
                                    : '—'}
                            </Detail>
                            <Detail term="Tribunal">
                                {publication.tribunal}
                                {publication.court_ref && ` (J.TR ${publication.court_ref})`}
                            </Detail>
                            <Detail term="Órgão">{publication.court_unit ?? '—'}</Detail>
                            <Detail term="Processo (CNJ)">
                                <span className="font-mono">{publication.case_number ?? '—'}</span>
                            </Detail>
                            <Detail term="Tipo">
                                {[publication.communication_type, publication.document_type]
                                    .filter(Boolean)
                                    .join(' — ') || '—'}
                            </Detail>
                            <Detail term="Classe">{publication.procedural_class ?? '—'}</Detail>
                            <Detail term="Meio">{labelFor(mediumLabels, publication.medium)}</Detail>
                            <Detail term="Situação">
                                {labelFor(publicationStatusLabels, publication.status)}
                                {publication.match_reason &&
                                    ` · ${labelFor(matchReasonLabels, publication.match_reason)}`}
                            </Detail>
                            <Detail term="Fonte">
                                {labelFor(sourceLabels, publication.source)} · id {publication.source_id}
                            </Detail>
                            <Detail term="Capturada em">{formatDateBR(publication.first_seen_at)}</Detail>
                            <Detail term="Última verificação">
                                {formatDateBR(publication.last_seen_at)}
                                {publication.revisions > 0 &&
                                    ` · ${publication.revisions} versão(ões) anterior(es) guardada(s)`}
                            </Detail>
                        </dl>
                        {publication.source_url && (
                            <p className="mt-4 text-sm">
                                <a
                                    href={publication.source_url}
                                    target="_blank"
                                    rel="noopener noreferrer"
                                    className="text-indigo-700 hover:underline"
                                >
                                    Abrir no sistema do tribunal (nova aba)
                                </a>
                            </p>
                        )}
                    </Card>

                    <Card id="text-title" title="Teor">
                        <div className="max-h-[32rem] overflow-y-auto whitespace-pre-wrap text-sm leading-relaxed text-slate-800">
                            {publication.text || '—'}
                        </div>
                        {publication.lawyers.length > 0 && (
                            <div className="mt-4 border-t border-slate-200 pt-4">
                                <h3 className="text-sm font-medium text-slate-700">Advogados destinatários</h3>
                                <ul className="mt-2 space-y-1 text-sm text-slate-700">
                                    {publication.lawyers.map((lawyer, index) => (
                                        <li key={index}>
                                            {lawyer.name}
                                            {lawyer.oab && <span className="text-slate-500"> — {lawyer.oab}</span>}
                                        </li>
                                    ))}
                                </ul>
                            </div>
                        )}
                    </Card>

                    {can_create_deadline && linked_case && !publication.cancelled && (
                        <DeadlineForm
                            action={`${base}/prazos`}
                            publication={publication}
                            legalCase={linked_case}
                            members={members}
                            suggestedUserId={suggested_user?.id ?? null}
                        />
                    )}
                </div>

                <div className="space-y-6">
                    <Card id="case-title" title="Processo">
                        {linked_case ? (
                            <p className="text-sm">
                                <Link
                                    href={`/erp/juridico/cases/${linked_case.id}`}
                                    className="font-medium text-indigo-700 hover:underline"
                                >
                                    {linked_case.title}
                                </Link>
                                {linked_case.case_number && (
                                    <span className="block font-mono text-xs text-slate-500">
                                        {linked_case.case_number}
                                    </span>
                                )}
                            </p>
                        ) : (
                            <p className="text-sm text-slate-600">
                                Nenhum processo do escritório tem este número CNJ.
                                {suggested_user && <> Advogado(a) intimado(a): {suggested_user.name}.</>}
                            </p>
                        )}
                        {can_manage && <LinkForm action={`${base}/processo`} cases={cases} current={linked_case} />}
                    </Card>

                    <Card id="deadlines-title" title="Prazos gerados">
                        {deadlines.length === 0 ? (
                            <p className="text-sm text-slate-600">Nenhum prazo gerado a partir desta publicação.</p>
                        ) : (
                            <ul className="space-y-2 text-sm">
                                {deadlines.map((deadline) => (
                                    <li key={deadline.id}>
                                        <span className="font-medium">{deadline.title}</span> — vence em{' '}
                                        {formatPlainDateBR(deadline.fatal_deadline)}
                                        {deadline.completed && ' (concluído)'}
                                        {deadline.cancelled && ' (cancelado)'}
                                    </li>
                                ))}
                            </ul>
                        )}
                        {can_create_deadline && !linked_case && (
                            <p className="mt-3 text-sm text-slate-600">
                                Vincule a publicação a um processo para gerar um prazo.
                            </p>
                        )}
                    </Card>

                    {can_manage && (
                        <Card id="triage-title" title="Triagem">
                            {pending && <DismissForm action={`${base}/descarte`} />}
                            {publication.status === 'dismissed' && (
                                <div className="space-y-3 text-sm">
                                    <p>
                                        Descartada:{' '}
                                        <span className="text-slate-700">{publication.dismissed_reason}</span>
                                    </p>
                                    <button
                                        type="button"
                                        className={buttonClass}
                                        onClick={() => router.delete(`${base}/descarte`)}
                                    >
                                        Devolver à caixa de entrada
                                    </button>
                                </div>
                            )}
                            {publication.status === 'processed' && (
                                <p className="text-sm text-slate-600">Publicação processada: prazo gerado.</p>
                            )}
                        </Card>
                    )}
                </div>
            </div>
        </ErpLayout>
    );
}

function LinkForm({ action, cases, current }: { action: string; cases: CaseSummary[]; current: CaseSummary | null }) {
    const form = useForm({ legal_case_id: current ? String(current.id) : '' });

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((values) => ({
            legal_case_id: values.legal_case_id === '' ? null : Number(values.legal_case_id),
        }));
        form.post(action, { preserveScroll: true });
    };

    return (
        <form onSubmit={submit} noValidate className="mt-4 space-y-3">
            <Field
                id="legal_case_id"
                label={current ? 'Alterar processo' : 'Vincular a um processo'}
                error={form.errors.legal_case_id}
            >
                <select
                    id="legal_case_id"
                    value={form.data.legal_case_id}
                    onChange={(e) => form.setData('legal_case_id', e.target.value)}
                    className={inputClass}
                    {...errorProps('legal_case_id', form.errors.legal_case_id)}
                >
                    <option value="">Selecione…</option>
                    {cases.map((c) => (
                        <option key={c.id} value={c.id}>
                            {c.case_number ? `${c.case_number} — ${c.title}` : c.title}
                        </option>
                    ))}
                </select>
            </Field>
            <button type="submit" disabled={form.processing} className={buttonClass}>
                Vincular
            </button>
        </form>
    );
}

function DismissForm({ action }: { action: string }) {
    const form = useForm({ reason: '' });

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(action, { preserveScroll: true });
    };

    return (
        <form onSubmit={submit} noValidate className="space-y-3">
            <Field id="reason" label="Motivo do descarte" error={form.errors.reason}>
                <textarea
                    id="reason"
                    rows={3}
                    maxLength={1000}
                    value={form.data.reason}
                    onChange={(e) => form.setData('reason', e.target.value)}
                    className={inputClass}
                    {...errorProps('reason', form.errors.reason)}
                />
            </Field>
            <button
                type="submit"
                disabled={form.processing}
                className="rounded-md border border-slate-300 bg-white px-4 py-2 text-sm font-medium text-slate-800 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600"
            >
                Descartar publicação
            </button>
        </form>
    );
}

function DeadlineForm({
    action,
    publication,
    legalCase,
    members,
    suggestedUserId,
}: {
    action: string;
    publication: PublicationView;
    legalCase: CaseSummary;
    members: { id: number; name: string }[];
    suggestedUserId: number | null;
}) {
    const form = useForm({
        title: publication.communication_type ? `Prazo — ${publication.communication_type}` : '',
        kind: 'procedural',
        length: '15',
        unit: 'business_days',
        doubled_reason: '',
        assignee_id: suggestedUserId ? String(suggestedUserId) : '',
        soft_offset_days: '2',
    });
    const { data, setData, errors, processing } = form;
    const [preview, setPreview] = useState<Preview>({ ready: false });
    const caseError = (errors as Record<string, string | undefined>).legal_case_id;

    useEffect(() => {
        const params = new URLSearchParams({
            legal_case_id: String(legalCase.id),
            kind: data.kind,
            trigger_kind: 'availability',
            trigger_date: publication.availability_date,
            length: data.length,
            unit: data.unit,
            soft_offset_days: data.soft_offset_days,
        });
        if (data.doubled_reason !== '') {
            params.set('doubled_reason', data.doubled_reason);
        }
        if (publication.court_ref) {
            params.set('court_ref', publication.court_ref);
        }

        const controller = new AbortController();
        const timer = window.setTimeout(() => {
            fetch(`/erp/juridico/prazos/calculo?${params.toString()}`, {
                headers: { Accept: 'application/json' },
                credentials: 'same-origin',
                signal: controller.signal,
            })
                .then((response) =>
                    response.ok
                        ? (response.json() as Promise<Preview>)
                        : { ready: true as const, error: 'Não foi possível calcular a prévia.' },
                )
                .then(setPreview)
                .catch(() => undefined);
        }, 300);

        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [
        legalCase.id,
        publication.availability_date,
        publication.court_ref,
        data.kind,
        data.length,
        data.unit,
        data.doubled_reason,
        data.soft_offset_days,
    ]);

    const setKind = (kind: string) => {
        setData((current) => ({
            ...current,
            kind,
            unit: UNITS[kind][0].value,
            doubled_reason: kind === 'procedural' ? current.doubled_reason : '',
        }));
    };

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((values) => ({
            ...values,
            length: Number(values.length),
            soft_offset_days: Number(values.soft_offset_days),
            assignee_id: values.assignee_id === '' ? null : Number(values.assignee_id),
            doubled_reason: values.doubled_reason === '' ? null : values.doubled_reason,
        }));
        form.post(action, { preserveScroll: true });
    };

    return (
        <Card id="new-deadline-title" title="Gerar prazo a partir desta publicação">
            <div className="grid gap-6 xl:grid-cols-2">
                <form onSubmit={submit} noValidate className="space-y-4">
                    <p className="text-sm text-slate-600">
                        Marco inicial: disponibilização no DJEN em{' '}
                        <strong>{formatPlainDateBR(publication.availability_date)}</strong>. Confirme a duração e os
                        demais campos; o cálculo é feito pelo motor de prazos.
                    </p>
                    {caseError && (
                        <p role="alert" className="text-sm text-red-700">
                            {caseError}
                        </p>
                    )}

                    <Field id="title" label="Título" error={errors.title}>
                        <input
                            id="title"
                            type="text"
                            maxLength={255}
                            value={data.title}
                            onChange={(e) => setData('title', e.target.value)}
                            className={inputClass}
                            {...errorProps('title', errors.title)}
                        />
                    </Field>

                    <fieldset>
                        <legend className="block text-sm font-medium text-slate-700">Tipo de prazo</legend>
                        <div className="mt-2 flex flex-wrap gap-6 text-sm">
                            <label className="flex items-center gap-2">
                                <input
                                    type="radio"
                                    name="kind"
                                    checked={data.kind === 'procedural'}
                                    onChange={() => setKind('procedural')}
                                />
                                Processual (dias úteis, Art. 219 CPC)
                            </label>
                            <label className="flex items-center gap-2">
                                <input
                                    type="radio"
                                    name="kind"
                                    checked={data.kind === 'substantive'}
                                    onChange={() => setKind('substantive')}
                                />
                                Material (Art. 132 CC)
                            </label>
                        </div>
                        {errors.kind && <p className="mt-1 text-sm text-red-700">{errors.kind}</p>}
                    </fieldset>

                    <div className="grid gap-4 sm:grid-cols-2">
                        <Field id="length" label="Duração" error={errors.length}>
                            <input
                                id="length"
                                type="number"
                                min={1}
                                max={3650}
                                value={data.length}
                                onChange={(e) => setData('length', e.target.value)}
                                className={inputClass}
                                {...errorProps('length', errors.length)}
                            />
                        </Field>
                        <Field id="unit" label="Unidade" error={errors.unit}>
                            <select
                                id="unit"
                                value={data.unit}
                                onChange={(e) => setData('unit', e.target.value)}
                                className={inputClass}
                                {...errorProps('unit', errors.unit)}
                            >
                                {UNITS[data.kind].map((u) => (
                                    <option key={u.value} value={u.value}>
                                        {u.label}
                                    </option>
                                ))}
                            </select>
                        </Field>
                    </div>

                    {data.kind === 'procedural' && (
                        <Field id="doubled_reason" label="Prazo em dobro" error={errors.doubled_reason}>
                            <select
                                id="doubled_reason"
                                value={data.doubled_reason}
                                onChange={(e) => setData('doubled_reason', e.target.value)}
                                className={inputClass}
                                {...errorProps('doubled_reason', errors.doubled_reason)}
                            >
                                {DOUBLING.map((d) => (
                                    <option key={d.value} value={d.value}>
                                        {d.label}
                                    </option>
                                ))}
                            </select>
                        </Field>
                    )}

                    <div className="grid gap-4 sm:grid-cols-2">
                        <Field
                            id="soft_offset_days"
                            label="Prazo interno (dias úteis antes)"
                            error={errors.soft_offset_days}
                        >
                            <input
                                id="soft_offset_days"
                                type="number"
                                min={0}
                                max={30}
                                value={data.soft_offset_days}
                                onChange={(e) => setData('soft_offset_days', e.target.value)}
                                className={inputClass}
                                {...errorProps('soft_offset_days', errors.soft_offset_days)}
                            />
                        </Field>
                        <Field id="assignee_id" label="Responsável" error={errors.assignee_id}>
                            <select
                                id="assignee_id"
                                value={data.assignee_id}
                                onChange={(e) => setData('assignee_id', e.target.value)}
                                className={inputClass}
                                {...errorProps('assignee_id', errors.assignee_id)}
                            >
                                <option value="">Sem responsável</option>
                                {members.map((m) => (
                                    <option key={m.id} value={m.id}>
                                        {m.name}
                                    </option>
                                ))}
                            </select>
                        </Field>
                    </div>

                    <button type="submit" disabled={processing} className={buttonClass}>
                        Salvar prazo
                    </button>
                </form>

                <section aria-labelledby="preview-title" aria-live="polite">
                    <h3 id="preview-title" className="mb-3 text-sm font-semibold text-slate-900">
                        Prévia do cálculo
                    </h3>
                    {!preview.ready && <p className="text-sm text-slate-500">Calculando…</p>}
                    {preview.ready && 'error' in preview && <p className="text-sm text-red-700">{preview.error}</p>}
                    {preview.ready && 'calculation' in preview && (
                        <CalculationTrail calculation={preview.calculation} />
                    )}
                </section>
            </div>
        </Card>
    );
}
