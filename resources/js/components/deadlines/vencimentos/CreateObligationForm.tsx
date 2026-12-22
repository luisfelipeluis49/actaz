import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { FormEnd } from '../../law/cases/FormFromButton';
import { Reveal, Unfold } from '../../motion';

import { vencimentosStrings as t } from '../../../i18n/vencimentos';
import { Button, FormField, Input, Select, Textarea } from '../../ui';
import type { CaseOption, KindOption, Member } from './types';

type CreateData = {
    kind: string;
    title: string;
    notes: string;
    due_on: string;
    recurrence_kind: string;
    recurrence_interval_days: string;
    recurrence_ends_on: string;
    lead_days: string;
    legal_case_id: string;
    responsible_user_id: string;
};

type Form = InertiaFormProps<CreateData>;

function WhatAndWhen({ form, kinds }: { form: Form; kinds: KindOption[] }) {
    return (
        <>
            <FormField id="ob-new-kind" label={t.create.kind}>
                <Select value={form.data.kind} onChange={(e) => form.setData('kind', e.target.value)} options={kinds} />
            </FormField>
            <FormField id="ob-new-title" label={t.create.title}>
                <Input
                    required
                    maxLength={255}
                    placeholder={t.create.titlePlaceholder}
                    value={form.data.title}
                    onChange={(e) => form.setData('title', e.target.value)}
                />
            </FormField>
            <FormField id="ob-new-due_on" label={t.create.dueOn}>
                <Input
                    type="date"
                    required
                    value={form.data.due_on}
                    onChange={(e) => form.setData('due_on', e.target.value)}
                />
            </FormField>
        </>
    );
}

function IntervalField({ form }: { form: Form }) {
    return (
        <Reveal>
            <FormField id="ob-new-interval" label={t.create.interval}>
                <Input
                    type="number"
                    min={1}
                    max={3660}
                    required
                    value={form.data.recurrence_interval_days}
                    onChange={(e) => form.setData('recurrence_interval_days', e.target.value)}
                />
            </FormField>
        </Reveal>
    );
}

function EndsOnField({ form }: { form: Form }) {
    return (
        <Reveal>
            <FormField id="ob-new-ends_on" label={t.create.endsOn}>
                <Input
                    type="date"
                    value={form.data.recurrence_ends_on}
                    onChange={(e) => form.setData('recurrence_ends_on', e.target.value)}
                />
            </FormField>
        </Reveal>
    );
}

function RecurrenceFields({ form }: { form: Form }) {
    const kind = form.data.recurrence_kind;
    return (
        <>
            <FormField id="ob-new-recurrence" label={t.create.recurrence}>
                <Select value={kind} onChange={(e) => form.setData('recurrence_kind', e.target.value)}>
                    <option value="none">{t.create.recurrenceNone}</option>
                    <option value="monthly">{t.create.recurrenceMonthly}</option>
                    <option value="yearly">{t.create.recurrenceYearly}</option>
                    <option value="custom_days">{t.create.recurrenceCustom}</option>
                </Select>
            </FormField>
            {kind === 'custom_days' && <IntervalField form={form} />}
            {kind !== 'none' && <EndsOnField form={form} />}
        </>
    );
}

function WhoAndWhere({ form, members, cases }: { form: Form; members: Member[]; cases: CaseOption[] }) {
    return (
        <>
            <FormField id="ob-new-lead_days" label={t.create.leadDays}>
                <Input value={form.data.lead_days} onChange={(e) => form.setData('lead_days', e.target.value)} />
            </FormField>
            <FormField id="ob-new-case" label={t.create.case}>
                <Select value={form.data.legal_case_id} onChange={(e) => form.setData('legal_case_id', e.target.value)}>
                    <option value="">{t.create.noCase}</option>
                    {cases.map((item) => (
                        <option key={item.id} value={String(item.id)}>
                            {item.label}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField id="ob-new-responsible" label={t.create.responsible}>
                <Select
                    value={form.data.responsible_user_id}
                    onChange={(e) => form.setData('responsible_user_id', e.target.value)}
                >
                    <option value="">{t.create.noResponsible}</option>
                    {members.map((member) => (
                        <option key={member.id} value={String(member.id)}>
                            {member.name}
                        </option>
                    ))}
                </Select>
            </FormField>
        </>
    );
}

function useCreateObligationForm(kinds: KindOption[], onDone: () => void) {
    const form = useForm<CreateData>({
        kind: kinds[0]?.value ?? 'outro',
        title: '',
        notes: '',
        due_on: '',
        recurrence_kind: 'none',
        recurrence_interval_days: '',
        recurrence_ends_on: '',
        lead_days: '30,15,7,1',
        legal_case_id: '',
        responsible_user_id: '',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post('/erp/juridico/vencimentos', {
            preserveScroll: true,
            onSuccess: () => {
                form.reset('title', 'notes', 'due_on');
                onDone();
            },
        });
    };
    return { form, submit };
}

type FormProps = { kinds: KindOption[]; members: Member[]; cases: CaseOption[] };

function ObligationFields({ form, kinds, members, cases }: FormProps & { form: Form }) {
    return (
        <>
            <WhatAndWhen form={form} kinds={kinds} />
            <RecurrenceFields form={form} />
            <WhoAndWhere form={form} members={members} cases={cases} />
            <FormField id="ob-new-notes" label={t.create.notes} className="md:col-span-2">
                <Textarea
                    maxLength={2000}
                    rows={2}
                    value={form.data.notes}
                    onChange={(e) => form.setData('notes', e.target.value)}
                />
            </FormField>
        </>
    );
}

function ObligationForm({ onDone, ...options }: FormProps & { onDone: () => void }) {
    const { form, submit } = useCreateObligationForm(options.kinds, onDone);
    return (
        <form onSubmit={submit} className="grid gap-3 md:grid-cols-2">
            <ObligationFields form={form} {...options} />
            <div className="md:col-span-2">
                <FormEnd onCancel={onDone}>
                    <Button type="submit" size="sm" disabled={form.processing}>
                        {t.create.submit}
                    </Button>
                </FormEnd>
            </div>
        </form>
    );
}

/** New obligation (Vencimentos): a due date with optional recurrence and alert lead days. */
export function CreateObligationForm(props: FormProps) {
    return (
        <Unfold label={t.create.heading} trigger={(trigger) => <Button {...trigger}>{t.create.heading}</Button>}>
            {(close) => <ObligationForm {...props} onDone={close} />}
        </Unfold>
    );
}
