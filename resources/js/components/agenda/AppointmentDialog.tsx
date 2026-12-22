import { router, useForm } from '@inertiajs/react';

import { FormDialog, MoreOptions, WIDE } from '../deadlines/FormDialog';
import { FormField, Input, Textarea } from '../ui';
import { addMinutes, minutesBetween } from './dates';
import { AreaField, CaseField, DeleteButton, MemberField } from './DialogFields';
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
    const options = { preserveScroll: true, onSuccess: onClose };
    const submit = () =>
        appointment
            ? form.put(`/erp/agenda/appointments/${appointment.id}`, options)
            : form.post('/erp/agenda/appointments', options);
    return { form, submit };
}

type FieldsProps = { form: ReturnType<typeof useAppointmentForm>['form'] };

type MomentProps = {
    id: string;
    label: string;
    value: string;
    allDay: boolean;
    error?: string;
    hint?: string;
    onChange: (value: string) => void;
};

/** A day and an hour; whole days only ask for the day, and the hour waits in case it is needed again. */
function MomentField({ id, label, value, allDay, error, hint, onChange }: MomentProps) {
    const [day, hour] = value.split('T');
    return (
        <FormField id={id} label={label} error={error} hint={hint} required>
            {allDay ? (
                <Input
                    key="day"
                    type="date"
                    value={day}
                    onChange={(e) => onChange(e.target.value && `${e.target.value}T${hour ?? '00:00'}`)}
                />
            ) : (
                <Input key="moment" type="datetime-local" value={value} onChange={(e) => onChange(e.target.value)} />
            )}
        </FormField>
    );
}

function WhenFields({ form: { data, setData, errors } }: FieldsProps) {
    /* An appointment that is moved takes its end along. */
    const moveStart = (starts_at: string) => {
        const length = minutesBetween(data.starts_at, data.ends_at);
        const ends_at = starts_at >= data.ends_at && length > 0 ? addMinutes(starts_at, length) : data.ends_at;
        setData({ ...data, starts_at, ends_at });
    };
    return (
        <>
            <MomentField
                id="appointment-starts-at"
                label={t.appointment.startsAt}
                value={data.starts_at}
                allDay={data.all_day}
                error={errors.starts_at}
                hint={t.appointment.timezoneHint}
                onChange={moveStart}
            />
            <MomentField
                id="appointment-ends-at"
                label={t.appointment.endsAt}
                value={data.ends_at}
                allDay={data.all_day}
                error={errors.ends_at}
                onChange={(value) => setData('ends_at', value)}
            />
            <label className={`flex w-fit cursor-pointer items-center gap-2.5 text-sm text-foreground ${WIDE}`}>
                <input
                    id="appointment-all-day"
                    type="checkbox"
                    className="ax-focus-ring size-4 rounded border-border-strong accent-primary"
                    checked={data.all_day}
                    onChange={(e) => setData('all_day', e.target.checked)}
                />
                {t.appointment.allDay}
            </label>
        </>
    );
}

function RareFields({ form, defaultArea }: FieldsProps & { defaultArea: Area }) {
    const { data, setData, errors } = form;
    const holds = data.area !== defaultArea || data.notes !== '' || Boolean(errors.area || errors.notes);
    return (
        <MoreOptions holds={holds} about={t.appointment.more}>
            <AreaField
                id="appointment-area"
                label={t.appointment.area}
                value={data.area}
                error={errors.area}
                onChange={(area) => setData('area', area)}
            />
            <FormField id="appointment-notes" label={t.appointment.notes} error={errors.notes} className={WIDE}>
                <Textarea rows={3} value={data.notes} onChange={(e) => setData('notes', e.target.value)} />
            </FormField>
        </MoreOptions>
    );
}

function WhereAndWho({ form, members }: FieldsProps & { members: MemberOption[] }) {
    const { data, setData, errors } = form;
    return (
        <>
            <FormField id="appointment-location" label={t.appointment.location} error={errors.location}>
                <Input value={data.location} onChange={(e) => setData('location', e.target.value)} maxLength={500} />
            </FormField>
            <MemberField
                id="appointment-responsible"
                label={t.appointment.responsible}
                members={members}
                value={data.responsible_user_id}
                error={errors.responsible_user_id}
                onChange={(value) => setData('responsible_user_id', value)}
            />
        </>
    );
}

/** Create (`appointment === null`) or edit an appointment. Times are São Paulo wall-clock times. */
export default function AppointmentDialog(props: Props) {
    const { appointment, defaultArea, members, cases, canViewCases, onClose } = props;
    const { form, submit } = useAppointmentForm(props);
    const { data, setData, errors } = form;
    const text = t.appointment;
    const destroy = () =>
        router.delete(`/erp/agenda/appointments/${appointment?.id}`, { preserveScroll: true, onSuccess: onClose });
    return (
        <FormDialog
            title={appointment ? text.editTitle : text.createTitle}
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel={appointment ? text.save : text.create}
            aside={appointment && <DeleteButton label={text.delete} question={text.confirmDelete} onDelete={destroy} />}
        >
            <FormField id="appointment-title" label={text.title} error={errors.title} required className={WIDE}>
                <Input
                    value={data.title}
                    onChange={(e) => setData('title', e.target.value)}
                    maxLength={255}
                    data-autofocus
                />
            </FormField>
            <WhenFields form={form} />
            <WhereAndWho form={form} members={members} />
            {canViewCases && (
                <CaseField
                    id="appointment-case"
                    label={text.case}
                    cases={cases}
                    value={data.legal_case_id}
                    error={errors.legal_case_id}
                    onChange={(value) => setData('legal_case_id', value)}
                />
            )}
            <RareFields form={form} defaultArea={defaultArea} />
        </FormDialog>
    );
}
