import { useForm } from '@inertiajs/react';

import { FormField, Input, Textarea } from '@/components/ui';

import { centsToInput, examinationStatusLabels, hearingStrings as t } from '../../i18n/hearings';
import { CaseSelectField, FormDialog, LabelSelectField, ResponsibleField, useCrudHandlers } from './form-parts';
import type { CaseOption, ExaminationView } from './types';

interface Props {
    examination: ExaminationView | null;
    /** Fixed case (dossier) or `null` to let the user pick one from `cases`. */
    caseId: number | null;
    cases?: CaseOption[];
    onClose: () => void;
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

interface FieldsProps {
    data: ExaminationFormData;
    errors: Partial<Record<keyof ExaminationFormData, string>>;
    setField: (field: keyof ExaminationFormData, value: string) => void;
}

interface TextFieldProps extends FieldsProps {
    id: string;
    name: keyof ExaminationFormData;
    label: string;
    type?: string;
    hint?: string;
    maxLength?: number;
    autoFocus?: boolean;
}

const FORM_ID = 'examination-dialog-form';

function TextField({
    id,
    name,
    label,
    type = 'text',
    hint,
    maxLength,
    autoFocus,
    data,
    errors,
    setField,
}: TextFieldProps) {
    return (
        <FormField id={id} label={label} error={errors[name]} hint={hint}>
            <Input
                type={type}
                value={data[name]}
                onChange={(e) => setField(name, e.target.value)}
                maxLength={maxLength}
                data-autofocus={autoFocus || undefined}
            />
        </FormField>
    );
}

function initialData(examination: ExaminationView | null, caseId: number | null): ExaminationFormData {
    return {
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
    };
}

function ExpertFields(fields: FieldsProps) {
    return (
        <>
            <div className="grid gap-4 sm:grid-cols-2">
                <TextField
                    {...fields}
                    id="examination-expert"
                    name="expert_name"
                    label={`${t.fields.expertName}*`}
                    maxLength={255}
                    autoFocus
                />
                <TextField
                    {...fields}
                    id="examination-specialty"
                    name="specialty"
                    label={t.fields.specialty}
                    maxLength={255}
                />
            </div>
            <div className="grid gap-4 sm:grid-cols-2">
                <TextField
                    {...fields}
                    id="examination-order-date"
                    name="appointment_order_date"
                    label={t.fields.appointmentOrderDate}
                    type="date"
                />
                <LabelSelectField
                    id="examination-status"
                    label={`${t.fields.status}*`}
                    labels={examinationStatusLabels}
                    value={fields.data.status}
                    onChange={(value) => fields.setField('status', value)}
                    error={fields.errors.status}
                />
            </div>
        </>
    );
}

function ScheduleFields(fields: FieldsProps) {
    return (
        <>
            <div className="grid gap-4 sm:grid-cols-2">
                <TextField
                    {...fields}
                    id="examination-at"
                    name="examination_at"
                    label={t.fields.examinationAt}
                    type="datetime-local"
                    hint={t.timezoneHint}
                />
                <TextField
                    {...fields}
                    id="examination-place"
                    name="examination_place"
                    label={t.fields.examinationPlace}
                    maxLength={500}
                />
            </div>
            <div className="grid gap-4 sm:grid-cols-2">
                <TextField
                    {...fields}
                    id="examination-report-due"
                    name="report_due_on"
                    label={t.fields.reportDueOn}
                    type="date"
                    hint={t.fields.reportDueHint}
                />
                <TextField {...fields} id="examination-fee" name="fee" label={t.fields.fee} hint={t.fields.feeHint} />
            </div>
        </>
    );
}

function PeopleFields({ examination, ...fields }: FieldsProps & { examination: ExaminationView | null }) {
    return (
        <>
            <div className="grid gap-4 sm:grid-cols-2">
                <TextField
                    {...fields}
                    id="examination-assistant"
                    name="assistant_expert_name"
                    label={t.fields.assistantExpert}
                    maxLength={255}
                />
                <ResponsibleField
                    id="examination-responsible"
                    label={t.fields.responsible}
                    caseId={fields.data.legal_case_id}
                    held={examination}
                    value={fields.data.responsible_user_id}
                    onChange={(value) => fields.setField('responsible_user_id', value)}
                    error={fields.errors.responsible_user_id}
                />
            </div>
            <FormField id="examination-notes" label={t.fields.notes} error={fields.errors.notes}>
                <Textarea
                    rows={3}
                    value={fields.data.notes}
                    onChange={(e) => fields.setField('notes', e.target.value)}
                />
            </FormField>
        </>
    );
}

/** Create (`examination === null`) or edit an expert examination (perícia). */
export default function ExaminationDialog({ examination, caseId, cases = [], onClose }: Props) {
    const form = useForm<ExaminationFormData>(initialData(examination, caseId));
    const { data, setData, errors, processing } = form;
    const fields: FieldsProps = { data, errors, setField: (field, value) => setData(field, value) };

    const { submit, destroy } = useCrudHandlers(
        form,
        '/erp/juridico/pericias',
        examination?.id ?? null,
        t.confirmDeleteExamination,
        onClose,
    );

    return (
        <FormDialog
            formId={FORM_ID}
            title={examination ? t.editExamination : t.newExamination}
            onSubmit={submit}
            onClose={onClose}
            processing={processing}
            onDelete={destroy}
        >
            {caseId === null && (
                <CaseSelectField
                    id="examination-case"
                    label={t.fields.case}
                    cases={cases}
                    value={data.legal_case_id}
                    onChange={(value) => setData('legal_case_id', value)}
                    error={errors.legal_case_id}
                />
            )}
            <ExpertFields {...fields} />
            <ScheduleFields {...fields} />
            <PeopleFields {...fields} examination={examination} />
        </FormDialog>
    );
}
