import { router, useForm } from '@inertiajs/react';

import { FormDialog, WIDE } from '../deadlines/FormDialog';
import { FormField, Input, Select, Textarea } from '../ui';
import { AreaField, CaseField, DeleteButton, MemberField } from './DialogFields';
import { agendaStrings as t } from './strings';
import type { Area, CaseOption, MemberOption, TaskCard, TaskPriority } from './types';

interface Props {
    task: TaskCard | null;
    defaultArea: Area;
    members: MemberOption[];
    cases: CaseOption[];
    canViewCases: boolean;
    onClose: () => void;
}

function useTaskForm(task: TaskCard | null, defaultArea: Area, onClose: () => void) {
    const form = useForm({
        title: task?.title ?? '',
        description: task?.description ?? '',
        area: task?.area ?? defaultArea,
        priority: (task?.priority ?? 'normal') as TaskPriority,
        assignee_id: task?.assignee_id ? String(task.assignee_id) : '',
        due_on: task?.due_on ?? '',
        legal_case_id: task?.legal_case_id ? String(task.legal_case_id) : '',
    });
    const options = { preserveScroll: true, onSuccess: onClose };
    const submit = () =>
        task ? form.put(`/erp/agenda/tasks/${task.id}`, options) : form.post('/erp/agenda/tasks', options);
    return { form, submit };
}

type FieldsProps = { form: ReturnType<typeof useTaskForm>['form'] };

function PriorityField({ form: { data, setData, errors } }: FieldsProps) {
    return (
        <FormField id="task-priority" label={t.task.priority} error={errors.priority} required>
            <Select value={data.priority} onChange={(e) => setData('priority', e.target.value as TaskPriority)}>
                {(Object.keys(t.priorities) as TaskPriority[]).map((priority) => (
                    <option key={priority} value={priority}>
                        {t.priorities[priority]}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

function WhoAndWhen({ form, members }: FieldsProps & { members: MemberOption[] }) {
    const { data, setData, errors } = form;
    return (
        <>
            <MemberField
                id="task-assignee"
                label={t.task.assignee}
                members={members}
                value={data.assignee_id}
                error={errors.assignee_id}
                onChange={(value) => setData('assignee_id', value)}
            />
            <FormField id="task-due-on" label={t.task.dueOn} error={errors.due_on}>
                <Input type="date" value={data.due_on} onChange={(e) => setData('due_on', e.target.value)} />
            </FormField>
            <PriorityField form={form} />
            <AreaField
                id="task-area"
                label={t.task.area}
                value={data.area}
                error={errors.area}
                onChange={(area) => setData('area', area)}
            />
        </>
    );
}

/** Create (`task === null`) or edit a task. Mount it with a `key` so its form resets per task. */
export default function TaskDialog({ task, defaultArea, members, cases, canViewCases, onClose }: Props) {
    const { form, submit } = useTaskForm(task, defaultArea, onClose);
    const { data, setData, errors } = form;
    const destroy = () => router.delete(`/erp/agenda/tasks/${task?.id}`, { preserveScroll: true, onSuccess: onClose });
    return (
        <FormDialog
            title={task ? t.task.editTitle : t.task.createTitle}
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel={task ? t.task.save : t.task.create}
            aside={task && <DeleteButton label={t.task.delete} question={t.task.confirmDelete} onDelete={destroy} />}
        >
            <FormField id="task-title" label={t.task.title} error={errors.title} required className={WIDE}>
                <Input
                    value={data.title}
                    onChange={(e) => setData('title', e.target.value)}
                    maxLength={255}
                    data-autofocus
                />
            </FormField>
            <WhoAndWhen form={form} members={members} />
            {canViewCases && (
                <CaseField
                    id="task-case"
                    label={t.task.case}
                    cases={cases}
                    value={data.legal_case_id}
                    error={errors.legal_case_id}
                    onChange={(value) => setData('legal_case_id', value)}
                />
            )}
            <FormField id="task-description" label={t.task.description} error={errors.description} className={WIDE}>
                <Textarea rows={3} value={data.description} onChange={(e) => setData('description', e.target.value)} />
            </FormField>
        </FormDialog>
    );
}
