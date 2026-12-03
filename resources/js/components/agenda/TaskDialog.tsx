import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { agendaStrings as t } from './strings';
import type { Area, CaseOption, MemberOption, TaskCard, TaskPriority } from './types';
import { Field, Modal, buttonClass, controlClass, describedBy } from './ui';

interface Props {
    task: TaskCard | null;
    defaultArea: Area;
    members: MemberOption[];
    cases: CaseOption[];
    canViewCases: boolean;
    onClose: () => void;
}

/** Create (`task === null`) or edit a task. Mount it with a `key` so its form resets per task. */
export default function TaskDialog({ task, defaultArea, members, cases, canViewCases, onClose }: Props) {
    const form = useForm({
        title: task?.title ?? '',
        description: task?.description ?? '',
        area: task?.area ?? defaultArea,
        priority: (task?.priority ?? 'normal') as TaskPriority,
        assignee_id: task?.assignee_id ? String(task.assignee_id) : '',
        due_on: task?.due_on ?? '',
        legal_case_id: task?.legal_case_id ? String(task.legal_case_id) : '',
    });
    const { data, setData, errors, processing } = form;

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

    return (
        <Modal open titleId="task-dialog-title" title={task ? t.task.editTitle : t.task.createTitle} onClose={onClose}>
            <form onSubmit={submit} noValidate className="flex flex-col gap-4">
                <Field id="task-title" label={`${t.task.title}*`} error={errors.title}>
                    <input
                        id="task-title"
                        className={controlClass}
                        value={data.title}
                        onChange={(e) => setData('title', e.target.value)}
                        required
                        maxLength={255}
                        autoFocus
                        aria-invalid={errors.title ? true : undefined}
                        aria-describedby={describedBy('task-title', errors.title)}
                    />
                </Field>

                <Field id="task-description" label={t.task.description} error={errors.description}>
                    <textarea
                        id="task-description"
                        className={controlClass}
                        rows={3}
                        value={data.description}
                        onChange={(e) => setData('description', e.target.value)}
                        aria-invalid={errors.description ? true : undefined}
                        aria-describedby={describedBy('task-description', errors.description)}
                    />
                </Field>

                <div className="grid gap-4 sm:grid-cols-2">
                    <Field id="task-area" label={`${t.task.area}*`} error={errors.area}>
                        <select
                            id="task-area"
                            className={controlClass}
                            value={data.area}
                            onChange={(e) => setData('area', e.target.value as Area)}
                            aria-invalid={errors.area ? true : undefined}
                            aria-describedby={describedBy('task-area', errors.area)}
                        >
                            {(Object.keys(t.areas) as Area[]).map((area) => (
                                <option key={area} value={area}>
                                    {t.areas[area]}
                                </option>
                            ))}
                        </select>
                    </Field>

                    <Field id="task-priority" label={`${t.task.priority}*`} error={errors.priority}>
                        <select
                            id="task-priority"
                            className={controlClass}
                            value={data.priority}
                            onChange={(e) => setData('priority', e.target.value as TaskPriority)}
                            aria-invalid={errors.priority ? true : undefined}
                            aria-describedby={describedBy('task-priority', errors.priority)}
                        >
                            {(Object.keys(t.priorities) as TaskPriority[]).map((priority) => (
                                <option key={priority} value={priority}>
                                    {t.priorities[priority]}
                                </option>
                            ))}
                        </select>
                    </Field>

                    <Field id="task-assignee" label={t.task.assignee} error={errors.assignee_id}>
                        <select
                            id="task-assignee"
                            className={controlClass}
                            value={data.assignee_id}
                            onChange={(e) => setData('assignee_id', e.target.value)}
                            aria-invalid={errors.assignee_id ? true : undefined}
                            aria-describedby={describedBy('task-assignee', errors.assignee_id)}
                        >
                            <option value="">{t.task.noAssignee}</option>
                            {members.map((member) => (
                                <option key={member.id} value={member.id}>
                                    {member.name}
                                </option>
                            ))}
                        </select>
                    </Field>

                    <Field id="task-due-on" label={t.task.dueOn} error={errors.due_on}>
                        <input
                            id="task-due-on"
                            type="date"
                            className={controlClass}
                            value={data.due_on}
                            onChange={(e) => setData('due_on', e.target.value)}
                            aria-invalid={errors.due_on ? true : undefined}
                            aria-describedby={describedBy('task-due-on', errors.due_on)}
                        />
                    </Field>
                </div>

                {canViewCases && (
                    <Field id="task-case" label={t.task.case} error={errors.legal_case_id}>
                        <select
                            id="task-case"
                            className={controlClass}
                            value={data.legal_case_id}
                            onChange={(e) => setData('legal_case_id', e.target.value)}
                            aria-invalid={errors.legal_case_id ? true : undefined}
                            aria-describedby={describedBy('task-case', errors.legal_case_id)}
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

                <div className="flex flex-wrap items-center justify-between gap-2 pt-2">
                    <div>
                        {task && (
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
