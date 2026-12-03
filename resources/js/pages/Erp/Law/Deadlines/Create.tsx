import { Head, Link, useForm } from '@inertiajs/react';
import { useEffect, useState, type FormEvent, type ReactNode } from 'react';
import CalculationTrail, { type Calculation } from '../../../../components/deadlines/CalculationTrail';
import ErpLayout from '../../../../layouts/ErpLayout';

interface CaseOption {
    id: number;
    title: string;
    case_number: string | null;
    court_ref: string | null;
}

interface MemberOption {
    id: number;
    name: string;
}

interface CourtOption {
    court_id: number;
    court_unit_id: number | null;
    code: string;
    label: string;
}

interface Props {
    firm: { id: number; name: string };
    cases: CaseOption[];
    members: MemberOption[];
    courts: CourtOption[];
}

type Preview =
    | { ready: false }
    | { ready: true; error: string }
    | { ready: true; court_ref: string | null; calculation: Calculation };

const TRIGGERS = [
    { value: 'availability', label: 'Disponibilização no DJe/DJEN' },
    { value: 'publication', label: 'Publicação' },
    { value: 'intimation', label: 'Intimação (consulta eletrônica)' },
    {
        value: 'tacit_electronic',
        label: 'Intimação eletrônica tácita (envio + 10 dias)',
    },
    { value: 'electronic_citation_confirmed', label: 'Citação eletrônica confirmada (Art. 231, IX, CPC)' },
    { value: 'manual', label: 'Dia do começo informado manualmente' },
];

/** The portal intimation of the same act (#103, F3): only with a DJe/DJEN trigger; the earlier date wins. */
const PORTAL_TRIGGERS = [
    { value: 'intimation', label: 'Intimação pelo portal (consulta eletrônica)' },
    { value: 'tacit_electronic', label: 'Intimação tácita pelo portal (envio + 10 dias)' },
];
const GAZETTE = ['availability', 'publication'];
const PORTAL = ['intimation', 'tacit_electronic', 'electronic_citation_confirmed'];

/**
 * Common substantive deadlines (#103, I3): both are filed in court, so they take the judicial nature (extended to
 * the next day with court business, Art. 975 §1º CPC); the calculation still shows the original date.
 */
const PRESETS = [
    {
        value: 'mandado_de_seguranca',
        label: 'Mandado de segurança — 120 dias (Lei 12.016/2009, Art. 23)',
        title: 'Impetração de mandado de segurança (Lei 12.016/2009, Art. 23)',
        length: '120',
        unit: 'days',
    },
    {
        value: 'acao_rescisoria',
        label: 'Ação rescisória — 2 anos (Art. 975 CPC)',
        title: 'Ajuizamento de ação rescisória (Art. 975 CPC)',
        length: '2',
        unit: 'years',
    },
];

/** CNJ segment J = 1 (Supremo Tribunal Federal), from a `J.TR[/unit]` code. */
const isStfCode = (code: string | null | undefined) => (code ?? '').split('/')[0].split('.')[0] === '1';

const UNITS: Record<string, { value: string; label: string }[]> = {
    procedural: [{ value: 'business_days', label: 'Dias úteis' }],
    substantive: [
        { value: 'days', label: 'Dias corridos' },
        { value: 'months', label: 'Meses' },
        { value: 'years', label: 'Anos' },
    ],
};

const NATURES = [
    {
        value: 'judicial',
        label: 'Judicial (ajuizamento)',
        hint: 'Cumprido com o ajuizamento, como a decadência do mandado de segurança ou da ação rescisória. Prorroga-se se vencer em dia sem expediente forense (Art. 975 §1º CPC).',
    },
    {
        value: 'extrajudicial',
        label: 'Extrajudicial',
        hint: 'Cumprido fora do Judiciário. Só se prorroga por fim de semana ou feriado civil (Art. 132 §1º CC); dias sem expediente apenas forense não prorrogam.',
    },
];

const DOUBLING = [
    { value: '', label: 'Sem prazo em dobro' },
    { value: 'public_prosecutor', label: 'Ministério Público (Art. 180 CPC)' },
    { value: 'public_treasury', label: 'Fazenda Pública (Art. 183 CPC)' },
    { value: 'public_defender', label: 'Defensoria Pública (Art. 186 CPC)' },
    {
        value: 'co_parties_distinct_counsel',
        label: 'Litisconsortes com procuradores distintos (Art. 229 CPC)',
    },
];

const inputClass =
    'mt-1 block w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-sm focus-visible:outline-2 focus-visible:outline-indigo-600 aria-[invalid=true]:border-red-500';

function Field({
    id,
    label,
    error,
    hint,
    children,
}: {
    id: string;
    label: string;
    error?: string;
    hint?: string;
    children: ReactNode;
}) {
    return (
        <div>
            <label htmlFor={id} className="block text-sm font-medium text-slate-700">
                {label}
            </label>
            {children}
            {hint && (
                <p id={`${id}-hint`} className="mt-1 text-xs text-slate-500">
                    {hint}
                </p>
            )}
            {error && (
                <p id={`${id}-error`} className="mt-1 text-sm text-red-700">
                    {error}
                </p>
            )}
        </div>
    );
}

function describedBy(id: string, error?: string, hint?: boolean): string | undefined {
    const ids = [hint ? `${id}-hint` : null, error ? `${id}-error` : null].filter(Boolean);
    return ids.length > 0 ? ids.join(' ') : undefined;
}

export default function DeadlinesCreate({ firm, cases, members, courts }: Props) {
    const form = useForm({
        legal_case_id: cases[0]?.id ? String(cases[0].id) : '',
        title: '',
        kind: 'procedural',
        trigger_kind: 'availability',
        trigger_date: '',
        length: '15',
        unit: 'business_days',
        doubled_reason: '',
        substantive_nature: 'judicial',
        assignee_id: '',
        court_ref: '',
        soft_offset_days: '2',
        alternate_trigger_kind: '',
        alternate_trigger_date: '',
        personal_intimation: false,
    });
    const { data, setData, errors, processing } = form;
    const [preview, setPreview] = useState<Preview>({ ready: false });
    const [preset, setPreset] = useState('');

    const selectedCase = cases.find((c) => String(c.id) === data.legal_case_id);
    const effectiveCourt = data.court_ref !== '' ? data.court_ref : (selectedCase?.court_ref ?? null);
    const stf = isStfCode(effectiveCourt);
    // H2 (#104): at the STF a private lawyer's deadline runs from the DJe; portal triggers only with the prerogative.
    const triggers = TRIGGERS.filter((t) => !stf || data.personal_intimation || !PORTAL.includes(t.value)).map((t) =>
        stf && t.value === 'publication' ? { ...t, label: 'Publicação — "DJ do dia" (Res. STF 700/2020, art. 3º)' } : t,
    );
    // At the STF the portal only counts for a party with the personal-intimation prerogative (H2).
    const offersPortal =
        data.kind === 'procedural' && GAZETTE.includes(data.trigger_kind) && (!stf || data.personal_intimation);

    // H3 (#104): an STF case starts from the publication ("DJ do dia").
    useEffect(() => {
        if (stf && data.trigger_kind === 'availability') {
            setData('trigger_kind', 'publication');
        }
        if (stf && !data.personal_intimation && PORTAL.includes(data.trigger_kind)) {
            setData('trigger_kind', 'publication');
        }
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [stf, data.personal_intimation]);

    const choosePreset = (value: string) => {
        setPreset(value);
        const chosen = PRESETS.find((p) => p.value === value);
        if (!chosen) {
            return;
        }
        setData((current) => ({
            ...current,
            kind: 'substantive',
            substantive_nature: 'judicial',
            unit: chosen.unit,
            length: chosen.length,
            doubled_reason: '',
            alternate_trigger_kind: '',
            alternate_trigger_date: '',
            title: current.title === '' ? chosen.title : current.title,
        }));
    };

    const setKind = (kind: string) => {
        setData((current) => ({
            ...current,
            kind,
            unit: UNITS[kind][0].value,
            doubled_reason: kind === 'procedural' ? current.doubled_reason : '',
        }));
    };

    useEffect(() => {
        const params = new URLSearchParams();
        for (const key of [
            'legal_case_id',
            'kind',
            'trigger_kind',
            'trigger_date',
            'length',
            'unit',
            'doubled_reason',
            'court_ref',
            'soft_offset_days',
        ] as const) {
            if (data[key] !== '') {
                params.set(key, data[key]);
            }
        }
        if (data.kind === 'substantive') {
            params.set('substantive_nature', data.substantive_nature);
        }
        if (offersPortal && data.alternate_trigger_kind !== '' && data.alternate_trigger_date !== '') {
            params.set('alternate_trigger_kind', data.alternate_trigger_kind);
            params.set('alternate_trigger_date', data.alternate_trigger_date);
        }
        if (data.personal_intimation) {
            params.set('personal_intimation', '1');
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
                        : {
                              ready: true as const,
                              error: 'Não foi possível calcular a prévia.',
                          },
                )
                .then(setPreview)
                .catch(() => undefined);
        }, 300);

        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [
        data.legal_case_id,
        data.kind,
        data.trigger_kind,
        data.trigger_date,
        data.length,
        data.unit,
        data.doubled_reason,
        data.substantive_nature,
        data.court_ref,
        data.soft_offset_days,
        data.alternate_trigger_kind,
        data.alternate_trigger_date,
        data.personal_intimation,
        offersPortal,
    ]);

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((values) => ({
            ...values,
            legal_case_id: values.legal_case_id === '' ? null : Number(values.legal_case_id),
            length: Number(values.length),
            soft_offset_days: Number(values.soft_offset_days),
            assignee_id: values.assignee_id === '' ? null : Number(values.assignee_id),
            doubled_reason: values.doubled_reason === '' ? null : values.doubled_reason,
            substantive_nature: values.kind === 'substantive' ? values.substantive_nature : null,
            court_ref: values.court_ref.trim() === '' ? null : values.court_ref.trim(),
            alternate_trigger_kind:
                offersPortal && values.alternate_trigger_kind !== '' ? values.alternate_trigger_kind : null,
            alternate_trigger_date:
                offersPortal && values.alternate_trigger_date !== '' ? values.alternate_trigger_date : null,
            personal_intimation: stf ? values.personal_intimation : null,
        }));
        form.post('/erp/juridico/prazos');
    };

    return (
        <ErpLayout firmName={firm.name} title="Novo prazo">
            <Head title="Novo prazo — ActaZ" />

            <div className="grid gap-8 lg:grid-cols-2">
                <form
                    onSubmit={submit}
                    noValidate
                    className="space-y-5 rounded-xl border border-slate-200 bg-white p-6"
                >
                    <Field id="legal_case_id" label="Processo" error={errors.legal_case_id}>
                        <select
                            id="legal_case_id"
                            value={data.legal_case_id}
                            onChange={(e) => setData('legal_case_id', e.target.value)}
                            aria-invalid={Boolean(errors.legal_case_id)}
                            aria-describedby={describedBy('legal_case_id', errors.legal_case_id)}
                            className={inputClass}
                            required
                        >
                            <option value="">Selecione…</option>
                            {cases.map((c) => (
                                <option key={c.id} value={c.id}>
                                    {c.case_number ? `${c.case_number} — ${c.title}` : c.title}
                                </option>
                            ))}
                        </select>
                    </Field>

                    <Field
                        id="preset"
                        label="Modelo (opcional)"
                        hint="Preenche tipo, natureza e duração. A memória de cálculo mostra a data original e a prorrogada."
                    >
                        <select
                            id="preset"
                            value={preset}
                            onChange={(e) => choosePreset(e.target.value)}
                            aria-describedby={describedBy('preset', undefined, true)}
                            className={inputClass}
                        >
                            <option value="">Nenhum</option>
                            {PRESETS.map((p) => (
                                <option key={p.value} value={p.value}>
                                    {p.label}
                                </option>
                            ))}
                        </select>
                    </Field>

                    <Field id="title" label="Título" error={errors.title}>
                        <input
                            id="title"
                            type="text"
                            value={data.title}
                            onChange={(e) => setData('title', e.target.value)}
                            aria-invalid={Boolean(errors.title)}
                            aria-describedby={describedBy('title', errors.title)}
                            className={inputClass}
                            maxLength={255}
                            required
                        />
                    </Field>

                    <fieldset>
                        <legend className="block text-sm font-medium text-slate-700">Tipo de prazo</legend>
                        <div className="mt-2 flex gap-6 text-sm">
                            <label className="flex items-center gap-2">
                                <input
                                    type="radio"
                                    name="kind"
                                    value="procedural"
                                    checked={data.kind === 'procedural'}
                                    onChange={() => setKind('procedural')}
                                    aria-describedby={errors.kind ? 'kind-error' : undefined}
                                />
                                Processual (dias úteis, Art. 219 CPC)
                            </label>
                            <label className="flex items-center gap-2">
                                <input
                                    type="radio"
                                    name="kind"
                                    value="substantive"
                                    checked={data.kind === 'substantive'}
                                    onChange={() => setKind('substantive')}
                                    aria-describedby={errors.kind ? 'kind-error' : undefined}
                                />
                                Material (Art. 132 CC)
                            </label>
                        </div>
                        {errors.kind && (
                            <p id="kind-error" className="mt-1 text-sm text-red-700">
                                {errors.kind}
                            </p>
                        )}
                    </fieldset>

                    <div className="grid gap-4 sm:grid-cols-2">
                        <Field id="trigger_kind" label="Marco inicial" error={errors.trigger_kind}>
                            <select
                                id="trigger_kind"
                                value={data.trigger_kind}
                                onChange={(e) => setData('trigger_kind', e.target.value)}
                                aria-invalid={Boolean(errors.trigger_kind)}
                                aria-describedby={describedBy('trigger_kind', errors.trigger_kind)}
                                className={inputClass}
                            >
                                {triggers.map((t) => (
                                    <option key={t.value} value={t.value}>
                                        {t.label}
                                    </option>
                                ))}
                            </select>
                        </Field>
                        <Field id="trigger_date" label="Data do marco inicial" error={errors.trigger_date}>
                            <input
                                id="trigger_date"
                                type="date"
                                value={data.trigger_date}
                                onChange={(e) => setData('trigger_date', e.target.value)}
                                aria-invalid={Boolean(errors.trigger_date)}
                                aria-describedby={describedBy('trigger_date', errors.trigger_date)}
                                className={inputClass}
                                required
                            />
                        </Field>
                    </div>

                    {stf && (
                        <div className="space-y-2 rounded-md border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900">
                            <p id="stf-note">
                                No STF, &quot;DJ do dia&quot; é tratado como data de publicação (Res. STF 700/2020, art.
                                3º); confirme a data de publicação na certidão do DJe.
                            </p>
                            <div className="flex items-start gap-2">
                                <input
                                    id="personal_intimation"
                                    type="checkbox"
                                    checked={data.personal_intimation}
                                    onChange={(e) => setData('personal_intimation', e.target.checked)}
                                    aria-describedby="personal_intimation-hint"
                                    className="mt-1 focus-visible:outline-2 focus-visible:outline-indigo-600"
                                />
                                <div>
                                    <label htmlFor="personal_intimation" className="font-medium">
                                        Parte com prerrogativa de intimação pessoal
                                    </label>
                                    <p id="personal_intimation-hint" className="text-xs">
                                        Fazenda Pública, Ministério Público ou Defensoria (Res. STF 700/2020, art. 3º, §
                                        2º). Só então a intimação pelo portal pode ser o marco inicial.
                                    </p>
                                </div>
                            </div>
                        </div>
                    )}

                    {offersPortal && (
                        <fieldset className="space-y-3 rounded-md border border-slate-200 p-3">
                            <legend className="px-1 text-sm font-medium text-slate-700">
                                Mesma intimação pelo portal (opcional)
                            </legend>
                            <p id="alternate-hint" className="text-xs text-slate-500">
                                Se o ato também foi intimado pelo portal do tribunal, informe aqui: as duas datas são
                                calculadas e a mais cedo é adotada (Tema 1.180 STJ × Res. CNJ 455/2022).
                            </p>
                            <div className="grid gap-4 sm:grid-cols-2">
                                <Field
                                    id="alternate_trigger_kind"
                                    label="Tipo da intimação pelo portal"
                                    error={errors.alternate_trigger_kind}
                                >
                                    <select
                                        id="alternate_trigger_kind"
                                        value={data.alternate_trigger_kind}
                                        onChange={(e) => setData('alternate_trigger_kind', e.target.value)}
                                        aria-invalid={Boolean(errors.alternate_trigger_kind)}
                                        aria-describedby={describedBy(
                                            'alternate_trigger_kind',
                                            errors.alternate_trigger_kind,
                                        )}
                                        className={inputClass}
                                    >
                                        <option value="">Não houve</option>
                                        {PORTAL_TRIGGERS.map((t) => (
                                            <option key={t.value} value={t.value}>
                                                {t.label}
                                            </option>
                                        ))}
                                    </select>
                                </Field>
                                <Field
                                    id="alternate_trigger_date"
                                    label="Data no portal"
                                    error={errors.alternate_trigger_date}
                                >
                                    <input
                                        id="alternate_trigger_date"
                                        type="date"
                                        value={data.alternate_trigger_date}
                                        onChange={(e) => setData('alternate_trigger_date', e.target.value)}
                                        aria-invalid={Boolean(errors.alternate_trigger_date)}
                                        aria-describedby={describedBy(
                                            'alternate_trigger_date',
                                            errors.alternate_trigger_date,
                                        )}
                                        className={inputClass}
                                    />
                                </Field>
                            </div>
                        </fieldset>
                    )}

                    <div className="grid gap-4 sm:grid-cols-2">
                        <Field id="length" label="Duração" error={errors.length}>
                            <input
                                id="length"
                                type="number"
                                min={1}
                                max={3650}
                                value={data.length}
                                onChange={(e) => setData('length', e.target.value)}
                                aria-invalid={Boolean(errors.length)}
                                aria-describedby={describedBy('length', errors.length)}
                                className={inputClass}
                                required
                            />
                        </Field>
                        <Field id="unit" label="Unidade" error={errors.unit}>
                            <select
                                id="unit"
                                value={data.unit}
                                onChange={(e) => setData('unit', e.target.value)}
                                aria-invalid={Boolean(errors.unit)}
                                aria-describedby={describedBy('unit', errors.unit)}
                                className={inputClass}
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
                        <Field
                            id="doubled_reason"
                            label="Prazo em dobro"
                            error={errors.doubled_reason}
                            hint="Escolha apenas quando a contagem em dobro se aplicar ao caso; o sistema nunca presume. As hipóteses não se acumulam (o prazo é dobrado uma única vez) e não valem nos Juizados Especiais nem quando a lei fixa prazo próprio."
                        >
                            <select
                                id="doubled_reason"
                                value={data.doubled_reason}
                                onChange={(e) => setData('doubled_reason', e.target.value)}
                                aria-invalid={Boolean(errors.doubled_reason)}
                                aria-describedby={describedBy('doubled_reason', errors.doubled_reason, true)}
                                className={inputClass}
                            >
                                {DOUBLING.map((d) => (
                                    <option key={d.value} value={d.value}>
                                        {d.label}
                                    </option>
                                ))}
                            </select>
                        </Field>
                    )}

                    {data.kind === 'substantive' && (
                        <fieldset aria-describedby={errors.substantive_nature ? 'substantive_nature-error' : undefined}>
                            <legend className="block text-sm font-medium text-slate-700">
                                Natureza do prazo material
                            </legend>
                            <div className="mt-2 space-y-3 text-sm">
                                {NATURES.map((nature) => (
                                    <div key={nature.value} className="flex items-start gap-2">
                                        <input
                                            id={`substantive_nature-${nature.value}`}
                                            type="radio"
                                            name="substantive_nature"
                                            value={nature.value}
                                            checked={data.substantive_nature === nature.value}
                                            onChange={() => setData('substantive_nature', nature.value)}
                                            aria-describedby={`substantive_nature-${nature.value}-hint`}
                                            className="mt-1 focus-visible:outline-2 focus-visible:outline-indigo-600"
                                        />
                                        <div>
                                            <label
                                                htmlFor={`substantive_nature-${nature.value}`}
                                                className="font-medium text-slate-800"
                                            >
                                                {nature.label}
                                            </label>
                                            <p
                                                id={`substantive_nature-${nature.value}-hint`}
                                                className="text-xs text-slate-500"
                                            >
                                                {nature.hint}
                                            </p>
                                        </div>
                                    </div>
                                ))}
                            </div>
                            {errors.substantive_nature && (
                                <p id="substantive_nature-error" className="mt-1 text-sm text-red-700">
                                    {errors.substantive_nature}
                                </p>
                            )}
                        </fieldset>
                    )}

                    <div className="grid gap-4 sm:grid-cols-2">
                        <Field
                            id="court_ref"
                            label="Tribunal"
                            error={errors.court_ref}
                            hint={
                                selectedCase?.court_ref
                                    ? `Sem seleção, usa o tribunal do número CNJ do processo: ${selectedCase.court_ref}.`
                                    : 'O calendário forense do tribunal escolhido entra no cálculo.'
                            }
                        >
                            <select
                                id="court_ref"
                                value={data.court_ref}
                                onChange={(e) => setData('court_ref', e.target.value)}
                                aria-invalid={Boolean(errors.court_ref)}
                                aria-describedby={describedBy('court_ref', errors.court_ref, true)}
                                className={inputClass}
                            >
                                <option value="">Tribunal não informado</option>
                                {courts.map((c) => (
                                    <option key={c.code} value={c.code}>
                                        {c.label}
                                    </option>
                                ))}
                            </select>
                        </Field>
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
                                aria-invalid={Boolean(errors.soft_offset_days)}
                                aria-describedby={describedBy('soft_offset_days', errors.soft_offset_days)}
                                className={inputClass}
                            />
                        </Field>
                    </div>

                    <Field id="assignee_id" label="Responsável" error={errors.assignee_id}>
                        <select
                            id="assignee_id"
                            value={data.assignee_id}
                            onChange={(e) => setData('assignee_id', e.target.value)}
                            aria-invalid={Boolean(errors.assignee_id)}
                            aria-describedby={describedBy('assignee_id', errors.assignee_id)}
                            className={inputClass}
                        >
                            <option value="">Sem responsável</option>
                            {members.map((m) => (
                                <option key={m.id} value={m.id}>
                                    {m.name}
                                </option>
                            ))}
                        </select>
                    </Field>

                    <div className="flex items-center gap-3">
                        <button
                            type="submit"
                            disabled={processing}
                            className="rounded-md bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-60 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600"
                        >
                            Salvar prazo
                        </button>
                        <Link
                            href="/erp/juridico/prazos"
                            className="text-sm text-slate-600 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                        >
                            Cancelar
                        </Link>
                    </div>
                </form>

                <section
                    aria-labelledby="preview-title"
                    aria-live="polite"
                    className="rounded-xl border border-slate-200 bg-white p-6"
                >
                    <h2 id="preview-title" className="mb-4 text-base font-semibold text-slate-900">
                        Prévia do cálculo
                    </h2>
                    {!preview.ready && (
                        <p className="text-sm text-slate-500">
                            Preencha processo, marco inicial, data e duração para ver a memória de cálculo.
                        </p>
                    )}
                    {preview.ready && 'error' in preview && <p className="text-sm text-red-700">{preview.error}</p>}
                    {preview.ready && 'calculation' in preview && (
                        <CalculationTrail calculation={preview.calculation} />
                    )}
                </section>
            </div>
        </ErpLayout>
    );
}
