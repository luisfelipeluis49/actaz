import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Dialog, FormField, Input, Select, Textarea } from '../ui';
import { AreaField, CaseField, DialogActions, MemberField } from './DialogFields';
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

    const submit = (e: FormEvent) => {
        e.preventDefault();
        const options = { preserveScroll: true, onSuccess: onClose };
        if (task) {
            form.put(`/erp/agenda/tasks/${task.id}`, options);
        } else {
            form.post('/erp/agenda/tasks', options);
        }
    };

    const destroy = () => {
        if (task && window.confirm(t.task.confirmDelete)) {
            router.delete(`/erp/agenda/tasks/${task.id}`, { preserveScroll: true, onSuccess: onClose });
        }
    };

    return { form, submit, destroy };
}

type TaskForm = ReturnType<typeof useTaskForm>['form'];

function TextFields({ form }: { form: TaskForm }) {
    const { data, setData, errors } = form;
    return (
        <>
            <FormField id="task-title" label={`${t.task.title}*`} error={errors.title}>
                <Input
                    value={data.title}
                    onChange={(e) => setData('title', e.target.value)}
                    required
                    maxLength={255}
                    data-autofocus
                />
            </FormField>
            <FormField id="task-description" label={t.task.description} error={errors.description}>
                <Textarea rows={3} value={data.description} onChange={(e) => setData('description', e.target.value)} />
            </FormField>
        </>
    );
}

function PriorityField({ form }: { form: TaskForm }) {
    const { data, setData, errors } = form;
    return (
        <FormField id="task-priority" label={`${t.task.priority}*`} error={errors.priority}>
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

function ScheduleFields({ form, members }: { form: TaskForm; members: MemberOption[] }) {
    const { data, setData, errors } = form;
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <AreaField
                id="task-area"
                label={`${t.task.area}*`}
                value={data.area}
                error={errors.area}
                onChange={(area) => setData('area', area)}
            />
            <PriorityField form={form} />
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
        </div>
    );
}

/** Create (`task === null`) or edit a task. Mount it with a `key` so its form resets per task. */
export default function TaskDialog(props: Props) {
    const { task, defaultArea, members, cases, canViewCases, onClose } = props;
    const { form, submit, destroy } = useTaskForm(task, defaultArea, onClose);

    return (
        <Dialog open onClose={onClose} title={task ? t.task.editTitle : t.task.createTitle} closeOnBackdrop={false}>
            <form onSubmit={submit} noValidate className="flex flex-col gap-4">
                <TextFields form={form} />
                <ScheduleFields form={form} members={members} />
                {canViewCases && (
                    <CaseField
                        id="task-case"
                        label={t.task.case}
                        cases={cases}
                        value={form.data.legal_case_id}
                        error={form.errors.legal_case_id}
                        onChange={(value) => form.setData('legal_case_id', value)}
                    />
                )}
                <DialogActions onDelete={task ? destroy : undefined} onCancel={onClose} processing={form.processing} />
            </form>
        </Dialog>
    );
}
