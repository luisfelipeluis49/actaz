import { FormField, Input, Select } from '../ui';
import {
    APPLIES_TO_LABEL,
    type AppliesTo,
    type CalendarScope,
    type CourtOption,
    ENTRY_TYPE_HINT,
    ENTRY_TYPE_LABEL,
    type EntryType,
    SCOPE_LABEL,
} from './types';
import { bindText, type EntryForm } from './useEntryForm';

function labelOptions<K extends string>(labels: Record<K, string>) {
    return (Object.keys(labels) as K[]).map((value) => ({ value, label: labels[value] }));
}

export function TypeFields({ form }: { form: EntryForm }) {
    const { data, errors } = form;
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <FormField id="entry_type" label="Tipo" error={errors.entry_type} hint={ENTRY_TYPE_HINT[data.entry_type]}>
                <Select {...bindText(form, 'entry_type')} options={labelOptions<EntryType>(ENTRY_TYPE_LABEL)} />
            </FormField>
            <FormField
                id="applies_to"
                label="Autos"
                error={errors.applies_to}
                hint="Entradas só para autos eletrônicos ou físicos aparecem como aviso no cálculo até o processo indicar o meio de tramitação."
            >
                <Select {...bindText(form, 'applies_to')} options={labelOptions<AppliesTo>(APPLIES_TO_LABEL)} />
            </FormField>
        </div>
    );
}

function ScopeTarget({ form, courts }: { form: EntryForm; courts: CourtOption[] }) {
    const { data, errors } = form;
    if (data.scope === 'segment') {
        return (
            <FormField
                id="segment"
                label="Segmento (J do número CNJ)"
                error={errors.segment}
                hint="Ex.: 4 Justiça Federal, 5 Justiça do Trabalho, 8 Justiça Estadual."
            >
                <Input type="number" min={1} max={9} {...bindText(form, 'segment')} />
            </FormField>
        );
    }
    if (data.scope === 'tribunal') {
        const tribunals = courts.filter((c) => c.court_unit_id === null);
        return (
            <FormField id="court_id" label="Tribunal" error={errors.court_id}>
                <Select
                    {...bindText(form, 'court_id')}
                    placeholder="Selecione…"
                    options={tribunals.map((c) => ({ value: String(c.court_id), label: c.label }))}
                />
            </FormField>
        );
    }
    if (data.scope === 'unit') {
        const units = courts.filter((c) => c.court_unit_id !== null);
        return (
            <FormField id="court_unit_id" label="Unidade" error={errors.court_unit_id}>
                <Select
                    {...bindText(form, 'court_unit_id')}
                    placeholder="Selecione…"
                    options={units.map((c) => ({ value: String(c.court_unit_id ?? ''), label: c.label }))}
                />
            </FormField>
        );
    }
    return null;
}

export function ScopeFields({ form, courts }: { form: EntryForm; courts: CourtOption[] }) {
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <FormField id="scope" label="Alcance" error={form.errors.scope}>
                <Select {...bindText(form, 'scope')} options={labelOptions<CalendarScope>(SCOPE_LABEL)} />
            </FormField>
            <ScopeTarget form={form} courts={courts} />
        </div>
    );
}

export function DateFields({ form, intraday }: { form: EntryForm; intraday: boolean }) {
    const { errors } = form;
    return (
        <>
            <div className="grid gap-4 sm:grid-cols-2">
                <FormField id="starts_on" label="Data inicial" error={errors.starts_on}>
                    <Input type="date" required {...bindText(form, 'starts_on')} />
                </FormField>
                <FormField id="ends_on" label="Data final" error={errors.ends_on}>
                    <Input type="date" required {...bindText(form, 'ends_on')} />
                </FormField>
            </div>
            {intraday && (
                <div className="grid gap-4 sm:grid-cols-2">
                    <FormField
                        id="starts_time"
                        label="Horário de início (Brasília)"
                        error={errors.starts_time}
                        hint="Ex.: expediente a partir das 13:00 ou indisponibilidade desde as 08:00."
                    >
                        <Input type="time" {...bindText(form, 'starts_time')} />
                    </FormField>
                    <FormField id="ends_time" label="Horário de término (Brasília)" error={errors.ends_time}>
                        <Input type="time" {...bindText(form, 'ends_time')} />
                    </FormField>
                </div>
            )}
        </>
    );
}

export function SourceFields({ form }: { form: EntryForm }) {
    const { errors } = form;
    return (
        <>
            <FormField
                id="legal_basis"
                label="Fundamento"
                error={errors.legal_basis}
                hint="Ato, número e data de publicação, ex.: Provimento CSM nº 2.813/2025 (DJE 25/11/2025)."
            >
                <Input maxLength={500} required {...bindText(form, 'legal_basis')} />
            </FormField>
            <FormField
                id="source_url"
                label="Link da fonte oficial"
                error={errors.source_url}
                hint="Serve de prova do feriado local na interposição de recurso (Art. 1.003 §6º CPC)."
            >
                <Input type="url" maxLength={1000} required {...bindText(form, 'source_url')} />
            </FormField>
        </>
    );
}
