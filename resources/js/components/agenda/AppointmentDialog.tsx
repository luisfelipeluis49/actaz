import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Dialog, FormField, Input, Textarea } from '../ui';
import { AreaField, CaseField, DialogActions, MemberField } from './DialogFields';
import { agendaStrings as t } from './strings';
import type { AppointmentItem, Area, CaseOption, MemberOption } from './types';

interface Props {
    appointment: AppointmentItem | null;
    defaultArea: Area;
    defaultStart: string;
    currentUserId: number;
    members: MemberOption[];
    cases: CaseOption[];
    canViewCases: boolean;
    onClose: () => void;
}

function initialData({ appointment, defaultArea, defaultStart, currentUserId }: Props) {
    return {
        title: appointment?.title ?? '',
        area: appointment?.area ?? defaultArea,
        starts_at: appointment?.starts_local ?? `${defaultStart}T09:00`,
        ends_at: appointment?.ends_local ?? `${defaultStart}T10:00`,
        all_day: appointment?.all_day ?? false,
        location: appointment?.location ?? '',
        responsible_user_id: String(appointment ? (appointment.responsible_user_id ?? '') : currentUserId),
        legal_case_id: appointment?.legal_case_id ? String(appointment.legal_case_id) : '',
        notes: appointment?.notes ?? '',
    };
}

function useAppointmentForm(props: Props) {
    const { appointment, onClose } = props;
    const form = useForm(initialData(props));

    const submit = (e: FormEvent) => {
        e.preventDefault();
        const options = { preserveScroll: true, onSuccess: onClose };
        if (appointment) {
            form.put(`/erp/agenda/appointments/${appointment.id}`, options);
        } else {
            form.post('/erp/agenda/appointments', options);
        }
    };

    const destroy = () => {
        if (appointment && window.confirm(t.appointment.confirmDelete)) {
            router.delete(`/erp/agenda/appointments/${appointment.id}`, { preserveScroll: true, onSuccess: onClose });
        }
    };

    return { form, submit, destroy };
}

type AppointmentForm = ReturnType<typeof useAppointmentForm>['form'];

function AllDayField({ form }: { form: AppointmentForm }) {
    return (
        <div className="flex items-center gap-2">
            <input
                id="appointment-all-day"
                type="checkbox"
                className="ax-focus-ring size-4 rounded border-border-strong accent-primary"
                checked={form.data.all_day}
                onChange={(e) => form.setData('all_day', e.target.checked)}
            />
            <label htmlFor="appointment-all-day" className="text-sm text-foreground">
                {t.appointment.allDay}
            </label>
        </div>
    );
}

function TimeFields({ form }: { form: AppointmentForm }) {
    const { data, setData, errors } = form;
    return (
        <>
            <div className="grid gap-4 sm:grid-cols-2">
                <FormField
                    id="appointment-starts-at"
                    label={`${t.appointment.startsAt}*`}
                    error={errors.starts_at}
                    hint={t.appointment.timezoneHint}
                >
                    <Input
                        type="datetime-local"
                        value={data.starts_at}
                        onChange={(e) => setData('starts_at', e.target.value)}
                        required
                    />
                </FormField>
                <FormField id="appointment-ends-at" label={`${t.appointment.endsAt}*`} error={errors.ends_at}>
                    <Input
                        type="datetime-local"
                        value={data.ends_at}
                        onChange={(e) => setData('ends_at', e.target.value)}
                        required
                    />
                </FormField>
            </div>
            <AllDayField form={form} />
        </>
    );
}

function PeopleFields({ form, members }: { form: AppointmentForm; members: MemberOption[] }) {
    const { data, setData, errors } = form;
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <AreaField
                id="appointment-area"
                label={`${t.appointment.area}*`}
                value={data.area}
                error={errors.area}
                onChange={(area) => setData('area', area)}
            />
            <MemberField
                id="appointment-responsible"
                label={t.appointment.responsible}
                members={members}
                value={data.responsible_user_id}
                error={errors.responsible_user_id}
                onChange={(value) => setData('responsible_user_id', value)}
            />
        </div>
    );
}

function DetailFields({
    form,
    cases,
    canViewCases,
}: {
    form: AppointmentForm;
    cases: CaseOption[];
    canViewCases: boolean;
}) {
    const { data, setData, errors } = form;
    return (
        <>
            <FormField id="appointment-location" label={t.appointment.location} error={errors.location}>
                <Input value={data.location} onChange={(e) => setData('location', e.target.value)} maxLength={500} />
            </FormField>
            {canViewCases && (
                <CaseField
                    id="appointment-case"
                    label={t.appointment.case}
                    cases={cases}
                    value={data.legal_case_id}
                    error={errors.legal_case_id}
                    onChange={(value) => setData('legal_case_id', value)}
                />
            )}
            <FormField id="appointment-notes" label={t.appointment.notes} error={errors.notes}>
                <Textarea rows={3} value={data.notes} onChange={(e) => setData('notes', e.target.value)} />
            </FormField>
        </>
    );
}

/** Create (`appointment === null`) or edit an appointment. Times are São Paulo wall-clock times. */
export default function AppointmentDialog(props: Props) {
    const { appointment, members, cases, canViewCases, onClose } = props;
    const { form, submit, destroy } = useAppointmentForm(props);
    const { data, setData, errors } = form;
    const title = appointment ? t.appointment.editTitle : t.appointment.createTitle;

    return (
        <Dialog open onClose={onClose} title={title} closeOnBackdrop={false}>
            <form onSubmit={submit} noValidate className="flex flex-col gap-4">
                <FormField id="appointment-title" label={`${t.appointment.title}*`} error={errors.title}>
                    <Input
                        value={data.title}
                        onChange={(e) => setData('title', e.target.value)}
                        required
                        maxLength={255}
                        data-autofocus
                    />
                </FormField>
                <TimeFields form={form} />
                <PeopleFields form={form} members={members} />
                <DetailFields form={form} cases={cases} canViewCases={canViewCases} />
                <DialogActions
                    onDelete={appointment ? destroy : undefined}
                    onCancel={onClose}
                    processing={form.processing}
                />
            </form>
        </Dialog>
    );
}
