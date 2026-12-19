import { useForm } from '@inertiajs/react';
import { type FormEvent, useId, useState } from 'react';

import { scheduleText } from '../../../i18n/relatorios';
import { Button, Dialog } from '../../ui';
import {
    initialFormData,
    type Member,
    type ScheduledReport,
    type ScheduleFormData,
    SCHEDULES_PATH,
    scheduleUrl,
    toPayload,
    validateSchedule,
} from './schedule-format';
import {
    CadenceFields,
    type FieldErrors,
    NameAndTabFields,
    RecipientsFieldset,
    ResponsibleField,
} from './ScheduleFormFields';

interface FormDialogProps {
    /** The schedule being edited, or null to create one. */
    schedule: ScheduledReport | null;
    tabs: string[];
    members: Member[];
    onClose: () => void;
}

/** Form state, client checks and the POST/PATCH with a numeric payload matching `ScheduleInput`. */
function useScheduleForm({ schedule, tabs, members, onClose }: FormDialogProps) {
    const form = useForm<ScheduleFormData>(initialFormData(schedule, tabs, members));
    const [clientErrors, setClientErrors] = useState<FieldErrors>({});
    form.transform((data) => toPayload(data) as unknown as ScheduleFormData);

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        const errors = validateSchedule(toPayload(form.data)) as FieldErrors;
        setClientErrors(errors);
        if (Object.keys(errors).length > 0) return;
        const options = { preserveScroll: true, onSuccess: onClose };
        if (schedule) form.patch(scheduleUrl(schedule.id), options);
        else form.post(SCHEDULES_PATH, options);
    }

    const errors = { ...(form.errors as FieldErrors), ...clientErrors };
    return { form, errors, submit };
}

function FormFooter({ formId, processing, onClose }: { formId: string; processing: boolean; onClose: () => void }) {
    return (
        <>
            <Button type="button" variant="secondary" onClick={onClose}>
                {scheduleText.cancel}
            </Button>
            <Button type="submit" form={formId} disabled={processing}>
                {scheduleText.save}
            </Button>
        </>
    );
}

/** Create/edit dialog. Mount it only while open, so each opening starts from fresh state. */
export function ScheduleFormDialog(props: FormDialogProps) {
    const { schedule, tabs, members, onClose } = props;
    const { form, errors, submit } = useScheduleForm(props);
    const formId = `agendamento-form-${useId()}`;
    const fieldProps = { data: form.data, setData: form.setData, errors };
    return (
        <Dialog
            open
            onClose={onClose}
            size="lg"
            closeOnBackdrop={false}
            title={schedule ? scheduleText.editTitle : scheduleText.createTitle}
            description={scheduleText.formDescription}
            footer={<FormFooter formId={formId} processing={form.processing} onClose={onClose} />}
        >
            <form id={formId} onSubmit={submit} noValidate className="grid gap-4 sm:grid-cols-2">
                <NameAndTabFields {...fieldProps} tabs={tabs} />
                <CadenceFields {...fieldProps} />
                <ResponsibleField {...fieldProps} members={members} />
                <RecipientsFieldset {...fieldProps} members={members} />
            </form>
        </Dialog>
    );
}
