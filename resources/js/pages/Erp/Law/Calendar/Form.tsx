import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';
import {
    APPLIES_TO_LABEL,
    ENTRY_TYPE_HINT,
    ENTRY_TYPE_LABEL,
    SCOPE_LABEL,
    STATUS_LABEL,
    formatPeriod,
    outageQualifies,
    type AppliesTo,
    type CalendarEntryRow,
    type CalendarScope,
    type CourtOption,
    type EntryType,
} from '../../../../components/calendar/types';
import ErpLayout from '../../../../layouts/ErpLayout';

type Mode = 'create' | 'edit' | 'approve';

interface Props {
    firm: { id: number; name: string };
    mode: Mode;
    entry: CalendarEntryRow | null;
    history: CalendarEntryRow[];
    courts: CourtOption[];
}

const TITLES: Record<Mode, string> = {
    create: 'Nova entrada do calendário',
    edit: 'Revisar entrada do calendário',
    approve: 'Aprovar sugestão para o escritório',
};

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

export default function CalendarForm({ firm, mode, entry, history, courts }: Props) {
    const tribunals = courts.filter((c) => c.court_unit_id === null);
    const units = courts.filter((c) => c.court_unit_id !== null);

    const form = useForm({
        scope: (entry?.scope ?? 'tribunal') as CalendarScope,
        segment: entry?.segment ? String(entry.segment) : '',
        court_id: entry?.court_id ? String(entry.court_id) : '',
        court_unit_id: entry?.court_unit_id ? String(entry.court_unit_id) : '',
        applies_to: (entry?.applies_to ?? 'all') as AppliesTo,
        entry_type: (entry?.entry_type ?? 'holiday') as EntryType,
        starts_on: entry?.starts_on ?? '',
        ends_on: entry?.ends_on ?? '',
        starts_time: entry?.starts_time ?? '',
        ends_time: entry?.ends_time ?? '',
        title: entry?.title ?? '',
        legal_basis: entry?.legal_basis ?? '',
        source_url: entry?.source_url ?? '',
        change_reason: '',
        outage_daytime_minutes: entry?.outage_daytime_minutes != null ? String(entry.outage_daytime_minutes) : '',
        outage_late_night: entry?.outage_late_night ?? false,
        // An outage entry recorded before #98 has no details and is treated as granted; keep that when editing it.
        outage_extension_granted:
            entry?.outage_extension_granted ??
            (entry?.entry_type === 'system_unavailability' &&
                entry.outage_daytime_minutes === null &&
                entry.outage_late_night === null),
        civil_holiday: entry?.civil_holiday ?? false,
    });
    const { data, setData, errors, processing } = form;
    const intraday = data.entry_type === 'partial_hours' || data.entry_type === 'system_unavailability';
    const outage = data.entry_type === 'system_unavailability';
    const outageExtends = outageQualifies(
        Number(data.outage_daytime_minutes || 0),
        data.outage_late_night,
        data.outage_extension_granted,
    );

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((values) => ({
            ...values,
            segment: values.segment === '' ? null : Number(values.segment),
            court_id: values.court_id === '' ? null : Number(values.court_id),
            court_unit_id: values.court_unit_id === '' ? null : Number(values.court_unit_id),
            starts_time: intraday && values.starts_time !== '' ? values.starts_time : null,
            ends_time: intraday && values.ends_time !== '' ? values.ends_time : null,
            change_reason: values.change_reason.trim() === '' ? null : values.change_reason,
            outage_daytime_minutes:
                outage && values.outage_daytime_minutes !== '' ? Number(values.outage_daytime_minutes) : null,
            outage_late_night: outage ? values.outage_late_night : null,
            outage_extension_granted: outage ? values.outage_extension_granted : null,
            civil_holiday: values.entry_type === 'holiday' ? values.civil_holiday : null,
        }));
        if (mode === 'edit' && entry) {
            form.put(`/erp/juridico/calendario/${entry.id}`);
        } else if (mode === 'approve' && entry) {
            form.post(`/erp/juridico/calendario/sugestoes/${entry.id}/aprovacao`);
        } else {
            form.post('/erp/juridico/calendario');
        }
    };

    const backHref = mode === 'approve' ? '/erp/juridico/calendario/sugestoes' : '/erp/juridico/calendario';

    return (
        <ErpLayout firmName={firm.name} title={TITLES[mode]}>
            <Head title={`${TITLES[mode]} — ActaZ`} />

            <div className="grid gap-8 lg:grid-cols-3">
                <form
                    onSubmit={submit}
                    noValidate
                    className="space-y-5 rounded-xl border border-slate-200 bg-white p-6 lg:col-span-2"
                >
                    {mode === 'approve' && (
                        <p className="rounded-md border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-900">
                            Confira na fonte o alcance (tribunal, comarca ou varas específicas), o tipo e os autos
                            afetados antes de aprovar. Uma suspensão aplicada a mais unidades do que o ato prevê deixa o
                            prazo calculado mais tarde que o real. A aprovação vale só para este escritório.
                        </p>
                    )}

                    <Field id="title" label="Descrição" error={errors.title}>
                        <input
                            id="title"
                            type="text"
                            value={data.title}
                            onChange={(e) => setData('title', e.target.value)}
                            aria-invalid={Boolean(errors.title)}
                            aria-describedby={describedBy('title', errors.title)}
                            className={inputClass}
                            maxLength={500}
                            required
                        />
                    </Field>

                    <div className="grid gap-4 sm:grid-cols-2">
                        <Field
                            id="entry_type"
                            label="Tipo"
                            error={errors.entry_type}
                            hint={ENTRY_TYPE_HINT[data.entry_type]}
                        >
                            <select
                                id="entry_type"
                                value={data.entry_type}
                                onChange={(e) => setData('entry_type', e.target.value as EntryType)}
                                aria-invalid={Boolean(errors.entry_type)}
                                aria-describedby={describedBy('entry_type', errors.entry_type, true)}
                                className={inputClass}
                            >
                                {(Object.keys(ENTRY_TYPE_LABEL) as EntryType[]).map((type) => (
                                    <option key={type} value={type}>
                                        {ENTRY_TYPE_LABEL[type]}
                                    </option>
                                ))}
                            </select>
                        </Field>
                        <Field
                            id="applies_to"
                            label="Autos"
                            error={errors.applies_to}
                            hint="Entradas só para autos eletrônicos ou físicos aparecem como aviso no cálculo até o processo indicar o meio de tramitação."
                        >
                            <select
                                id="applies_to"
                                value={data.applies_to}
                                onChange={(e) => setData('applies_to', e.target.value as AppliesTo)}
                                aria-invalid={Boolean(errors.applies_to)}
                                aria-describedby={describedBy('applies_to', errors.applies_to, true)}
                                className={inputClass}
                            >
                                {(Object.keys(APPLIES_TO_LABEL) as AppliesTo[]).map((value) => (
                                    <option key={value} value={value}>
                                        {APPLIES_TO_LABEL[value]}
                                    </option>
                                ))}
                            </select>
                        </Field>
                    </div>

                    <div className="grid gap-4 sm:grid-cols-2">
                        <Field id="scope" label="Alcance" error={errors.scope}>
                            <select
                                id="scope"
                                value={data.scope}
                                onChange={(e) => setData('scope', e.target.value as CalendarScope)}
                                aria-invalid={Boolean(errors.scope)}
                                aria-describedby={describedBy('scope', errors.scope)}
                                className={inputClass}
                            >
                                {(Object.keys(SCOPE_LABEL) as CalendarScope[]).map((scope) => (
                                    <option key={scope} value={scope}>
                                        {SCOPE_LABEL[scope]}
                                    </option>
                                ))}
                            </select>
                        </Field>

                        {data.scope === 'segment' && (
                            <Field
                                id="segment"
                                label="Segmento (J do número CNJ)"
                                error={errors.segment}
                                hint="Ex.: 4 Justiça Federal, 5 Justiça do Trabalho, 8 Justiça Estadual."
                            >
                                <input
                                    id="segment"
                                    type="number"
                                    min={1}
                                    max={9}
                                    value={data.segment}
                                    onChange={(e) => setData('segment', e.target.value)}
                                    aria-invalid={Boolean(errors.segment)}
                                    aria-describedby={describedBy('segment', errors.segment, true)}
                                    className={inputClass}
                                />
                            </Field>
                        )}
                        {data.scope === 'tribunal' && (
                            <Field id="court_id" label="Tribunal" error={errors.court_id}>
                                <select
                                    id="court_id"
                                    value={data.court_id}
                                    onChange={(e) => setData('court_id', e.target.value)}
                                    aria-invalid={Boolean(errors.court_id)}
                                    aria-describedby={describedBy('court_id', errors.court_id)}
                                    className={inputClass}
                                >
                                    <option value="">Selecione…</option>
                                    {tribunals.map((c) => (
                                        <option key={c.court_id} value={c.court_id}>
                                            {c.label}
                                        </option>
                                    ))}
                                </select>
                            </Field>
                        )}
                        {data.scope === 'unit' && (
                            <Field id="court_unit_id" label="Unidade" error={errors.court_unit_id}>
                                <select
                                    id="court_unit_id"
                                    value={data.court_unit_id}
                                    onChange={(e) => setData('court_unit_id', e.target.value)}
                                    aria-invalid={Boolean(errors.court_unit_id)}
                                    aria-describedby={describedBy('court_unit_id', errors.court_unit_id)}
                                    className={inputClass}
                                >
                                    <option value="">Selecione…</option>
                                    {units.map((c) => (
                                        <option key={c.court_unit_id} value={c.court_unit_id ?? ''}>
                                            {c.label}
                                        </option>
                                    ))}
                                </select>
                            </Field>
                        )}
                    </div>

                    <div className="grid gap-4 sm:grid-cols-2">
                        <Field id="starts_on" label="Data inicial" error={errors.starts_on}>
                            <input
                                id="starts_on"
                                type="date"
                                value={data.starts_on}
                                onChange={(e) => setData('starts_on', e.target.value)}
                                aria-invalid={Boolean(errors.starts_on)}
                                aria-describedby={describedBy('starts_on', errors.starts_on)}
                                className={inputClass}
                                required
                            />
                        </Field>
                        <Field id="ends_on" label="Data final" error={errors.ends_on}>
                            <input
                                id="ends_on"
                                type="date"
                                value={data.ends_on}
                                onChange={(e) => setData('ends_on', e.target.value)}
                                aria-invalid={Boolean(errors.ends_on)}
                                aria-describedby={describedBy('ends_on', errors.ends_on)}
                                className={inputClass}
                                required
                            />
                        </Field>
                    </div>

                    {intraday && (
                        <div className="grid gap-4 sm:grid-cols-2">
                            <Field
                                id="starts_time"
                                label="Horário de início (Brasília)"
                                error={errors.starts_time}
                                hint="Ex.: expediente a partir das 13:00 ou indisponibilidade desde as 08:00."
                            >
                                <input
                                    id="starts_time"
                                    type="time"
                                    value={data.starts_time}
                                    onChange={(e) => setData('starts_time', e.target.value)}
                                    aria-invalid={Boolean(errors.starts_time)}
                                    aria-describedby={describedBy('starts_time', errors.starts_time, true)}
                                    className={inputClass}
                                />
                            </Field>
                            <Field id="ends_time" label="Horário de término (Brasília)" error={errors.ends_time}>
                                <input
                                    id="ends_time"
                                    type="time"
                                    value={data.ends_time}
                                    onChange={(e) => setData('ends_time', e.target.value)}
                                    aria-invalid={Boolean(errors.ends_time)}
                                    aria-describedby={describedBy('ends_time', errors.ends_time)}
                                    className={inputClass}
                                />
                            </Field>
                        </div>
                    )}

                    {data.entry_type === 'holiday' && (
                        <div className="rounded-md border border-slate-200 p-4">
                            <div className="flex items-start gap-2 text-sm">
                                <input
                                    id="civil_holiday"
                                    type="checkbox"
                                    checked={data.civil_holiday}
                                    onChange={(e) => setData('civil_holiday', e.target.checked)}
                                    aria-describedby="civil_holiday-hint"
                                    className="mt-1 focus-visible:outline-2 focus-visible:outline-indigo-600"
                                />
                                <label htmlFor="civil_holiday" className="text-slate-700">
                                    Também é feriado civil (lei estadual ou municipal)
                                </label>
                            </div>
                            <p id="civil_holiday-hint" className="mt-1 text-sm text-slate-600">
                                Marque só se a lei torna o dia feriado em todo o local deste lançamento (ex.: 9 de julho
                                em São Paulo). Feriado civil prorroga prazos materiais extrajudiciais (Código Civil,
                                art. 132, § 1º); feriado apenas forense, não.
                            </p>
                        </div>
                    )}

                    {outage && (
                        <fieldset className="space-y-4 rounded-md border border-slate-200 p-4">
                            <legend className="px-1 text-sm font-medium text-slate-700">
                                Indisponibilidade (Res. CNJ 185/2013, Art. 11)
                            </legend>
                            <Field
                                id="outage_daytime_minutes"
                                label="Minutos de indisponibilidade entre 6h e 23h"
                                error={errors.outage_daytime_minutes}
                                hint="Some todos os períodos do dia, contínuos ou não. Informe 0 se não houve."
                            >
                                <input
                                    id="outage_daytime_minutes"
                                    type="number"
                                    min={0}
                                    max={1020}
                                    value={data.outage_daytime_minutes}
                                    onChange={(e) => setData('outage_daytime_minutes', e.target.value)}
                                    aria-invalid={Boolean(errors.outage_daytime_minutes)}
                                    aria-describedby={describedBy(
                                        'outage_daytime_minutes',
                                        errors.outage_daytime_minutes,
                                        true,
                                    )}
                                    className={inputClass}
                                    required
                                />
                            </Field>
                            <div className="flex items-start gap-2 text-sm">
                                <input
                                    id="outage_late_night"
                                    type="checkbox"
                                    checked={data.outage_late_night}
                                    onChange={(e) => setData('outage_late_night', e.target.checked)}
                                    aria-describedby={errors.outage_late_night ? 'outage_late_night-error' : undefined}
                                    className="mt-1 focus-visible:outline-2 focus-visible:outline-indigo-600"
                                />
                                <label htmlFor="outage_late_night" className="text-slate-700">
                                    Houve indisponibilidade entre 23h e 24h
                                </label>
                            </div>
                            {errors.outage_late_night && (
                                <p id="outage_late_night-error" className="text-sm text-red-700">
                                    {errors.outage_late_night}
                                </p>
                            )}
                            <div className="flex items-start gap-2 text-sm">
                                <input
                                    id="outage_extension_granted"
                                    type="checkbox"
                                    checked={data.outage_extension_granted}
                                    onChange={(e) => setData('outage_extension_granted', e.target.checked)}
                                    aria-describedby={
                                        errors.outage_extension_granted ? 'outage_extension_granted-error' : undefined
                                    }
                                    className="mt-1 focus-visible:outline-2 focus-visible:outline-indigo-600"
                                />
                                <label htmlFor="outage_extension_granted" className="text-slate-700">
                                    Ato do tribunal (portaria ou certidão) concede a prorrogação
                                </label>
                            </div>
                            {errors.outage_extension_granted && (
                                <p id="outage_extension_granted-error" className="text-sm text-red-700">
                                    {errors.outage_extension_granted}
                                </p>
                            )}
                            <p
                                role="status"
                                className={
                                    outageExtends
                                        ? 'rounded-md bg-emerald-50 px-3 py-2 text-sm text-emerald-900'
                                        : 'rounded-md bg-amber-50 px-3 py-2 text-sm text-amber-900'
                                }
                            >
                                {outageExtends
                                    ? 'Esta indisponibilidade prorroga o dia do começo ou do vencimento que cair nela.'
                                    : 'Esta indisponibilidade não prorroga prazos: fica registrada e aparece como aviso no cálculo.'}
                            </p>
                        </fieldset>
                    )}

                    <Field
                        id="legal_basis"
                        label="Fundamento"
                        error={errors.legal_basis}
                        hint="Ato, número e data de publicação, ex.: Provimento CSM nº 2.813/2025 (DJE 25/11/2025)."
                    >
                        <input
                            id="legal_basis"
                            type="text"
                            value={data.legal_basis}
                            onChange={(e) => setData('legal_basis', e.target.value)}
                            aria-invalid={Boolean(errors.legal_basis)}
                            aria-describedby={describedBy('legal_basis', errors.legal_basis, true)}
                            className={inputClass}
                            maxLength={500}
                            required
                        />
                    </Field>

                    <Field
                        id="source_url"
                        label="Link da fonte oficial"
                        error={errors.source_url}
                        hint="Serve de prova do feriado local na interposição de recurso (Art. 1.003 §6º CPC)."
                    >
                        <input
                            id="source_url"
                            type="url"
                            value={data.source_url}
                            onChange={(e) => setData('source_url', e.target.value)}
                            aria-invalid={Boolean(errors.source_url)}
                            aria-describedby={describedBy('source_url', errors.source_url, true)}
                            className={inputClass}
                            maxLength={1000}
                            required
                        />
                    </Field>

                    {mode === 'edit' && (
                        <Field id="change_reason" label="Motivo da revisão" error={errors.change_reason}>
                            <textarea
                                id="change_reason"
                                value={data.change_reason}
                                onChange={(e) => setData('change_reason', e.target.value)}
                                aria-invalid={Boolean(errors.change_reason)}
                                aria-describedby={describedBy('change_reason', errors.change_reason)}
                                className={inputClass}
                                rows={3}
                                maxLength={1000}
                                required
                            />
                        </Field>
                    )}

                    <p className="text-xs text-slate-500">
                        Ao salvar, a entrada vale imediatamente para o escritório. Prazos abertos afetados não são
                        alterados: o novo prazo fatal aparece em Prazos para ser aceito ou descartado.
                    </p>

                    <div className="flex items-center gap-3">
                        <button
                            type="submit"
                            disabled={processing}
                            className="rounded-md bg-indigo-600 px-4 py-2 text-sm font-medium text-white hover:bg-indigo-700 disabled:opacity-60 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600"
                        >
                            {mode === 'approve' ? 'Aprovar para o escritório' : 'Salvar'}
                        </button>
                        <Link
                            href={backHref}
                            className="text-sm text-slate-600 hover:underline focus-visible:outline-2 focus-visible:outline-indigo-600"
                        >
                            Cancelar
                        </Link>
                    </div>
                </form>

                {history.length > 0 && (
                    <section
                        aria-labelledby="history-title"
                        className="rounded-xl border border-slate-200 bg-white p-6"
                    >
                        <h2 id="history-title" className="mb-4 text-base font-semibold text-slate-900">
                            Revisões
                        </h2>
                        <ol className="space-y-3 text-sm">
                            {history.map((revision) => (
                                <li key={revision.id} className="border-b border-slate-100 pb-3 last:border-0">
                                    <p className="font-medium text-slate-900">
                                        Revisão {revision.revision} · {STATUS_LABEL[revision.status].label}
                                    </p>
                                    <p className="text-slate-700">
                                        {formatPeriod(revision)} — {revision.title}
                                    </p>
                                    {revision.change_reason && (
                                        <p className="text-xs text-slate-500">Motivo: {revision.change_reason}</p>
                                    )}
                                </li>
                            ))}
                        </ol>
                    </section>
                )}
            </div>
        </ErpLayout>
    );
}
