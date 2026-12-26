import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { useState } from 'react';

import { hintFor } from '../../i18n/unreadable';
import { checkboxClass } from '../finance/part-a/shared';
import { shortDate, today } from '../finance/part-b/dates';
import { bind } from '../finance/part-b/forms/bind';
import { FormDialog, WIDE } from '../finance/part-b/forms/FormDialog';
import { staying } from '../finance/part-b/forms/staying';
import { FormField, Input, Select, Textarea, useToast } from '../ui';
import {
    type CaseOption,
    duration,
    HOURS_URL,
    parseDuration,
    spokenDuration,
    type TimeEntry,
    totalMinutes,
    weekOf,
} from './hours';

type EntryData = {
    legal_case_id: string;
    worked_on: string;
    duration: string;
    description: string;
    billable: boolean;
};
type EntryForm = InertiaFormProps<EntryData>;

export type EntryDialogProps = {
    entries: TimeEntry[];
    cases: CaseOption[];
    /** Any day of the week on screen. */
    week: string;
    /** The day that was pressed; today when nothing says otherwise. */
    date?: string;
    /** The hours to change; without them the dialog records new ones. */
    entry?: TimeEntry;
    onClose: () => void;
};

const startOf = ({ entry, date }: EntryDialogProps): EntryData => ({
    legal_case_id: String(entry?.legal_case_id ?? ''),
    worked_on: entry?.worked_on ?? date ?? today(),
    duration: entry ? duration(entry.minutes) : '',
    description: entry?.description_unreadable ? '' : (entry?.description ?? ''),
    billable: entry?.billable ?? true,
});

function useEntry(props: EntryDialogProps) {
    const { entry, week, onClose } = props;
    const { notify } = useToast();
    const form = useForm<EntryData>(startOf(props));
    const { worked_on: day } = form.data;
    const onSaved = () => {
        onClose();
        /* The page holds one week only: hours of another day would vanish without a word. */
        if (weekOf(week).includes(day)) return;
        const title = `Horas salvas em ${shortDate(day)}`;
        notify({
            tone: 'success',
            title,
            description: 'Esse dia é de outra semana. Use os botões de semana para chegar até ele.',
        });
    };
    const submit = () => {
        form.transform((data) => {
            const minutes = parseDuration(data.duration);
            const length = minutes === null ? data.duration : duration(minutes);
            return { ...data, legal_case_id: Number(data.legal_case_id), duration: length };
        });
        const options = staying(onSaved);
        if (entry) form.put(`${HOURS_URL}/${entry.id}`, options);
        else form.post(HOURS_URL, options);
    };
    return { form, submit };
}

const FORMATS = 'Ex.: 1h30, 1:30 ou 90 (minutos)';

/** What was understood, and what the day comes to with it. */
function durationHint({ worked_on: day, duration: typed }: EntryData, { entries, entry }: EntryDialogProps): string {
    const minutes = parseDuration(typed);
    if (minutes === null) return FORMATS;
    const others = totalMinutes(entries.filter(({ id, worked_on: date }) => date === day && id !== entry?.id));
    const understood = spokenDuration(minutes);
    return others > 0 ? `${understood}, ${duration(others + minutes)} no dia` : understood;
}

function CaseField({ form, entries, cases }: { form: EntryForm } & Pick<EntryDialogProps, 'entries' | 'cases'>) {
    const used = new Map(entries.map(({ legal_case_id: id, case_title: title }) => [id, title]));
    const groups = [
        { label: 'Usados nesta semana', options: Array.from(used, ([id, title]) => ({ id, title })) },
        { label: 'Outros processos', options: cases.filter(({ id }) => !used.has(id)) },
    ].filter(({ options }) => options.length > 0);
    return (
        <FormField label="Processo" error={form.errors.legal_case_id} className={WIDE}>
            <Select {...bind(form, 'legal_case_id')} placeholder="Selecione" required>
                {groups.map(({ label, options }) => (
                    <optgroup key={label} label={label}>
                        {options.map(({ id, title }) => (
                            <option key={id} value={id}>
                                {title}
                            </option>
                        ))}
                    </optgroup>
                ))}
            </Select>
        </FormField>
    );
}

function WorkField({ form, lost }: { form: EntryForm; lost?: boolean }) {
    return (
        <FormField label="O que foi feito" hint={hintFor(lost)} error={form.errors.description} className={WIDE}>
            <Textarea {...bind(form, 'description')} maxLength={500} rows={3} required={!lost} />
        </FormField>
    );
}

export function EntryDialog(asked: EntryDialogProps) {
    /* As asked: a saved entry is already in the list while the dialog folds back, and would count twice. */
    const [props] = useState(asked);
    const { entry, onClose } = props;
    const { form, submit } = useEntry(props);
    const { data, errors } = form;
    return (
        <FormDialog
            title={entry ? 'Editar horas' : 'Registrar horas'}
            description={entry ? undefined : 'Ficam em rascunho até você enviar para aprovação.'}
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel={entry ? 'Salvar horas' : 'Registrar horas'}
        >
            <CaseField form={form} entries={props.entries} cases={props.cases} />
            <FormField label="Data" error={errors.worked_on}>
                <Input type="date" {...bind(form, 'worked_on')} required />
            </FormField>
            <FormField label="Duração" hint={durationHint(data, props)} error={errors.duration}>
                <Input {...bind(form, 'duration')} placeholder="1h30" autoComplete="off" required />
            </FormField>
            <WorkField form={form} lost={entry?.description_unreadable} />
            <label className={`flex min-h-8 cursor-pointer items-center gap-2.5 text-sm ${WIDE}`}>
                <input
                    type="checkbox"
                    name="billable"
                    className={checkboxClass}
                    checked={data.billable}
                    onChange={(event) => form.setData('billable', event.target.checked)}
                />
                Faturável: o cliente paga por estas horas
            </label>
        </FormDialog>
    );
}
