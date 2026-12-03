import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Field, Modal, buttonClass, controlClass, describedBy } from '../agenda/ui';
import { centsToInput, examinationStatusLabels, hearingStrings as t } from '../../i18n/hearings';
import type { CaseOption, ExaminationView, MemberOption } from './types';

interface Props {
    examination: ExaminationView | null;
    /** Fixed case (dossier) or `null` to let the user pick one from `cases`. */
    caseId: number | null;
    cases?: CaseOption[];
    members: MemberOption[];
    onClose: () => void;
}

interface TextFieldProps {
    id: string;
    name: keyof ExaminationFormData;
    label: string;
    type?: string;
    hint?: string;
    maxLength?: number;
}

interface ExaminationFormData {
    legal_case_id: string;
    expert_name: string;
    specialty: string;
    appointment_order_date: string;
    examination_at: string;
    examination_place: string;
    report_due_on: string;
    assistant_expert_name: string;
    fee: string;
    status: string;
    responsible_user_id: string;
    notes: string;
}

/** Create (`examination === null`) or edit an expert examination (perícia). */
export default function ExaminationDialog({ examination, caseId, cases = [], members, onClose }: Props) {
    const form = useForm<ExaminationFormData>({
        legal_case_id: String(examination?.legal_case_id ?? caseId ?? ''),
        expert_name: examination?.expert_name ?? '',
        specialty: examination?.specialty ?? '',
        appointment_order_date: examination?.appointment_order_date ?? '',
        examination_at: examination?.examination_local ?? '',
        examination_place: examination?.examination_place ?? '',
        report_due_on: examination?.report_due_on ?? '',
        assistant_expert_name: examination?.assistant_expert_name ?? '',
        fee: centsToInput(examination?.fee_cents ?? null),
        status: examination?.status ?? 'appointed',
        responsible_user_id: examination?.responsible_user_id ? String(examination.responsible_user_id) : '',
        notes: examination?.notes ?? '',
    });
    const { data, setData, errors, processing } = form;

    const submit = (event: FormEvent) => {
        event.preventDefault();
        const options = { preserveScroll: true, onSuccess: onClose };
        if (examination) {
            form.put(`/erp/juridico/pericias/${examination.id}`, options);
        } else {
            form.post('/erp/juridico/pericias', options);
        }
    };

    const destroy = () => {
        if (examination && window.confirm(t.confirmDeleteExamination)) {
            router.delete(`/erp/juridico/pericias/${examination.id}`, { preserveScroll: true, onSuccess: onClose });
        }
    };

    const TextField = ({ id, name, label, type = 'text', hint, maxLength }: TextFieldProps) => (
        <Field id={id} label={label} error={errors[name]} hint={hint}>
            <input
                id={id}
                type={type}
                className={controlClass}
                value={data[name]}
                onChange={(e) => setData(name, e.target.value)}
                maxLength={maxLength}
                aria-invalid={errors[name] ? true : undefined}
                aria-describedby={describedBy(id, errors[name], hint)}
            />
        </Field>
    );

    return (
        <Modal
            open
            titleId="examination-dialog-title"
            title={examination ? t.editExamination : t.newExamination}
            onClose={onClose}
        >
            <form onSubmit={submit} noValidate className="flex flex-col gap-4">
                {caseId === null && (
                    <Field id="examination-case" label={`${t.fields.case}*`} error={errors.legal_case_id}>
                        <select
                            id="examination-case"
                            className={controlClass}
                            value={data.legal_case_id}
                            onChange={(e) => setData('legal_case_id', e.target.value)}
                            aria-invalid={errors.legal_case_id ? true : undefined}
                            aria-describedby={describedBy('examination-case', errors.legal_case_id)}
                        >
                            <option value="">{t.selectCase}</option>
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

                <div className="grid gap-4 sm:grid-cols-2">
                    {TextField({
                        id: 'examination-expert',
                        name: 'expert_name',
                        label: `${t.fields.expertName}*`,
                        maxLength: 255,
                    })}
                    {TextField({
                        id: 'examination-specialty',
                        name: 'specialty',
                        label: t.fields.specialty,
                        maxLength: 255,
                    })}
                </div>

                <div className="grid gap-4 sm:grid-cols-2">
                    {TextField({
                        id: 'examination-order-date',
                        name: 'appointment_order_date',
                        label: t.fields.appointmentOrderDate,
                        type: 'date',
                    })}
                    <Field id="examination-status" label={`${t.fields.status}*`} error={errors.status}>
                        <select
                            id="examination-status"
                            className={controlClass}
                            value={data.status}
                            onChange={(e) => setData('status', e.target.value)}
                            aria-invalid={errors.status ? true : undefined}
                            aria-describedby={describedBy('examination-status', errors.status)}
                        >
                            {Object.entries(examinationStatusLabels).map(([value, label]) => (
                                <option key={value} value={value}>
                                    {label}
                                </option>
                            ))}
                        </select>
                    </Field>
                </div>

                <div className="grid gap-4 sm:grid-cols-2">
                    {TextField({
                        id: 'examination-at',
                        name: 'examination_at',
                        label: t.fields.examinationAt,
                        type: 'datetime-local',
                        hint: t.timezoneHint,
                    })}
                    {TextField({
                        id: 'examination-place',
                        name: 'examination_place',
                        label: t.fields.examinationPlace,
                        maxLength: 500,
                    })}
                </div>

                <div className="grid gap-4 sm:grid-cols-2">
                    {TextField({
                        id: 'examination-report-due',
                        name: 'report_due_on',
                        label: t.fields.reportDueOn,
                        type: 'date',
                        hint: t.fields.reportDueHint,
                    })}
                    {TextField({
                        id: 'examination-fee',
                        name: 'fee',
                        label: t.fields.fee,
                        hint: t.fields.feeHint,
                    })}
                </div>

                <div className="grid gap-4 sm:grid-cols-2">
                    {TextField({
                        id: 'examination-assistant',
                        name: 'assistant_expert_name',
                        label: t.fields.assistantExpert,
                        maxLength: 255,
                    })}
                    <Field id="examination-responsible" label={t.fields.responsible} error={errors.responsible_user_id}>
                        <select
                            id="examination-responsible"
                            className={controlClass}
                            value={data.responsible_user_id}
                            onChange={(e) => setData('responsible_user_id', e.target.value)}
                            aria-invalid={errors.responsible_user_id ? true : undefined}
                            aria-describedby={describedBy('examination-responsible', errors.responsible_user_id)}
                        >
                            <option value="">{t.noResponsible}</option>
                            {members.map((member) => (
                                <option key={member.id} value={member.id}>
                                    {member.name}
                                </option>
                            ))}
                        </select>
                    </Field>
                </div>

                <Field id="examination-notes" label={t.fields.notes} error={errors.notes}>
                    <textarea
                        id="examination-notes"
                        className={controlClass}
                        rows={3}
                        value={data.notes}
                        onChange={(e) => setData('notes', e.target.value)}
                        aria-invalid={errors.notes ? true : undefined}
                        aria-describedby={describedBy('examination-notes', errors.notes)}
                    />
                </Field>

                <div className="flex flex-wrap items-center justify-between gap-2 pt-2">
                    <div>
                        {examination && (
                            <button type="button" className={buttonClass.danger} onClick={destroy}>
                                Excluir
                            </button>
                        )}
                    </div>
                    <div className="flex gap-2">
                        <button type="button" className={buttonClass.secondary} onClick={onClose}>
                            Cancelar
                        </button>
                        <button type="submit" className={buttonClass.primary} disabled={processing}>
                            Salvar
                        </button>
                    </div>
                </div>
            </form>
        </Modal>
    );
}
