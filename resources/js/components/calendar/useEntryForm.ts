import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { type AppliesTo, type CalendarEntryRow, type CalendarScope, type EntryType, outageQualifies } from './types';

export type EntryFormMode = 'create' | 'edit' | 'approve';

function initialValues(entry: CalendarEntryRow | null) {
    return {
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
    };
}

export type EntryValues = ReturnType<typeof initialValues>;

const toId = (value: string) => (value === '' ? null : Number(value));

function payload(values: EntryValues, intraday: boolean, outage: boolean) {
    return {
        ...values,
        segment: toId(values.segment),
        court_id: toId(values.court_id),
        court_unit_id: toId(values.court_unit_id),
        starts_time: intraday && values.starts_time !== '' ? values.starts_time : null,
        ends_time: intraday && values.ends_time !== '' ? values.ends_time : null,
        change_reason: values.change_reason.trim() === '' ? null : values.change_reason,
        outage_daytime_minutes:
            outage && values.outage_daytime_minutes !== '' ? Number(values.outage_daytime_minutes) : null,
        outage_late_night: outage ? values.outage_late_night : null,
        outage_extension_granted: outage ? values.outage_extension_granted : null,
        civil_holiday: values.entry_type === 'holiday' ? values.civil_holiday : null,
    };
}

export function useEntryForm(mode: EntryFormMode, entry: CalendarEntryRow | null) {
    const form = useForm(initialValues(entry));
    const { data } = form;
    const intraday = data.entry_type === 'partial_hours' || data.entry_type === 'system_unavailability';
    const outage = data.entry_type === 'system_unavailability';
    const outageExtends = outageQualifies(
        Number(data.outage_daytime_minutes || 0),
        data.outage_late_night,
        data.outage_extension_granted,
    );
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((values) => payload(values, intraday, outage));
        if (mode === 'edit' && entry) {
            form.put(`/erp/juridico/calendario/${entry.id}`);
        } else if (mode === 'approve' && entry) {
            form.post(`/erp/juridico/calendario/sugestoes/${entry.id}/aprovacao`);
        } else {
            form.post('/erp/juridico/calendario');
        }
    };
    return { form, intraday, outage, outageExtends, submit };
}

export type EntryForm = ReturnType<typeof useEntryForm>['form'];
type TextKey = { [K in keyof EntryValues]: EntryValues[K] extends string ? K : never }[keyof EntryValues];

/** `value`/`onChange` for a text-valued field. */
export function bindText(form: EntryForm, key: TextKey) {
    return {
        value: form.data[key],
        onChange: (e: { target: { value: string } }) => form.setData(key, e.target.value as never),
    };
}
