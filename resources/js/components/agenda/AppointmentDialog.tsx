import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { agendaStrings as t } from './strings';
import type { AppointmentItem, Area, CaseOption, MemberOption } from './types';
import { Field, Modal, buttonClass, controlClass, describedBy } from './ui';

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

/** Create (`appointment === null`) or edit an appointment. Times are São Paulo wall-clock times. */
export default function AppointmentDialog({
    appointment,
    defaultArea,
    defaultStart,
    currentUserId,
    members,
    cases,
    canViewCases,
    onClose,
}: Props) {
    const form = useForm({
        title: appointment?.title ?? '',
        area: appointment?.area ?? defaultArea,
        starts_at: appointment?.starts_local ?? `${defaultStart}T09:00`,
        ends_at: appointment?.ends_local ?? `${defaultStart}T10:00`,
        all_day: appointment?.all_day ?? false,
        location: appointment?.location ?? '',
        responsible_user_id: String(appointment ? (appointment.responsible_user_id ?? '') : currentUserId),
        legal_case_id: appointment?.legal_case_id ? String(appointment.legal_case_id) : '',
        notes: appointment?.notes ?? '',
    });
    const { data, setData, errors, processing } = form;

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

    return (
        <Modal
            open
            titleId="appointment-dialog-title"
            title={appointment ? t.appointment.editTitle : t.appointment.createTitle}
            onClose={onClose}
        >
            <form onSubmit={submit} noValidate className="flex flex-col gap-4">
                <Field id="appointment-title" label={`${t.appointment.title}*`} error={errors.title}>
                    <input
                        id="appointment-title"
                        className={controlClass}
                        value={data.title}
                        onChange={(e) => setData('title', e.target.value)}
                        required
                        maxLength={255}
                        autoFocus
                        aria-invalid={errors.title ? true : undefined}
                        aria-describedby={describedBy('appointment-title', errors.title)}
                    />
                </Field>

                <div className="grid gap-4 sm:grid-cols-2">
                    <Field
                        id="appointment-starts-at"
                        label={`${t.appointment.startsAt}*`}
                        error={errors.starts_at}
                        hint={t.appointment.timezoneHint}
                    >
                        <input
                            id="appointment-starts-at"
                            type="datetime-local"
                            className={controlClass}
                            value={data.starts_at}
                            onChange={(e) => setData('starts_at', e.target.value)}
                            required
                            aria-invalid={errors.starts_at ? true : undefined}
                            aria-describedby={describedBy(
                                'appointment-starts-at',
                                errors.starts_at,
                                t.appointment.timezoneHint,
                            )}
                        />
                    </Field>
                    <Field id="appointment-ends-at" label={`${t.appointment.endsAt}*`} error={errors.ends_at}>
                        <input
                            id="appointment-ends-at"
                            type="datetime-local"
                            className={controlClass}
                            value={data.ends_at}
                            onChange={(e) => setData('ends_at', e.target.value)}
                            required
                            aria-invalid={errors.ends_at ? true : undefined}
                            aria-describedby={describedBy('appointment-ends-at', errors.ends_at)}
                        />
                    </Field>
                </div>

                <div className="flex items-center gap-2">
                    <input
                        id="appointment-all-day"
                        type="checkbox"
                        className="size-4 rounded border-slate-300 focus-visible:outline-2 focus-visible:outline-indigo-600"
                        checked={data.all_day}
                        onChange={(e) => setData('all_day', e.target.checked)}
                    />
                    <label htmlFor="appointment-all-day" className="text-sm text-slate-700">
                        {t.appointment.allDay}
                    </label>
                </div>

                <div className="grid gap-4 sm:grid-cols-2">
                    <Field id="appointment-area" label={`${t.appointment.area}*`} error={errors.area}>
                        <select
                            id="appointment-area"
                            className={controlClass}
                            value={data.area}
                            onChange={(e) => setData('area', e.target.value as Area)}
                            aria-invalid={errors.area ? true : undefined}
                            aria-describedby={describedBy('appointment-area', errors.area)}
                        >
                            {(Object.keys(t.areas) as Area[]).map((area) => (
                                <option key={area} value={area}>
                                    {t.areas[area]}
                                </option>
                            ))}
                        </select>
                    </Field>
                    <Field
                        id="appointment-responsible"
                        label={t.appointment.responsible}
                        error={errors.responsible_user_id}
                    >
                        <select
                            id="appointment-responsible"
                            className={controlClass}
                            value={data.responsible_user_id}
                            onChange={(e) => setData('responsible_user_id', e.target.value)}
                            aria-invalid={errors.responsible_user_id ? true : undefined}
                            aria-describedby={describedBy('appointment-responsible', errors.responsible_user_id)}
                        >
                            <option value="">{t.task.noAssignee}</option>
                            {members.map((member) => (
                                <option key={member.id} value={member.id}>
                                    {member.name}
                                </option>
                            ))}
                        </select>
                    </Field>
                </div>

                <Field id="appointment-location" label={t.appointment.location} error={errors.location}>
                    <input
                        id="appointment-location"
                        className={controlClass}
                        value={data.location}
                        onChange={(e) => setData('location', e.target.value)}
                        maxLength={500}
                        aria-invalid={errors.location ? true : undefined}
                        aria-describedby={describedBy('appointment-location', errors.location)}
                    />
                </Field>

                {canViewCases && (
                    <Field id="appointment-case" label={t.appointment.case} error={errors.legal_case_id}>
                        <select
                            id="appointment-case"
                            className={controlClass}
                            value={data.legal_case_id}
                            onChange={(e) => setData('legal_case_id', e.target.value)}
                            aria-invalid={errors.legal_case_id ? true : undefined}
                            aria-describedby={describedBy('appointment-case', errors.legal_case_id)}
                        >
                            <option value="">{t.task.noCase}</option>
                            {cases.map((legalCase) => (
                                <option key={legalCase.id} value={legalCase.id}>
                                    {legalCase.case_number
                                        ? `${legalCase.case_number} — ${legalCase.title}`
                                        : legalCase.title}
                                </option>
                            ))}
                        </select>
                    </Field>
                )}

                <Field id="appointment-notes" label={t.appointment.notes} error={errors.notes}>
                    <textarea
                        id="appointment-notes"
                        className={controlClass}
                        rows={3}
                        value={data.notes}
                        onChange={(e) => setData('notes', e.target.value)}
                        aria-invalid={errors.notes ? true : undefined}
                        aria-describedby={describedBy('appointment-notes', errors.notes)}
                    />
                </Field>

                <div className="flex flex-wrap items-center justify-between gap-2 pt-2">
                    <div>
                        {appointment && (
                            <button type="button" className={buttonClass.danger} onClick={destroy}>
                                {t.actions.delete}
                            </button>
                        )}
                    </div>
                    <div className="flex gap-2">
                        <button type="button" className={buttonClass.secondary} onClick={onClose}>
                            {t.actions.cancel}
                        </button>
                        <button type="submit" className={buttonClass.primary} disabled={processing}>
                            {t.actions.save}
                        </button>
                    </div>
                </div>
            </form>
        </Modal>
    );
}
