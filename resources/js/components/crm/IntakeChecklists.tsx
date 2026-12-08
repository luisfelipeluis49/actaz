import { Form, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';
import { formatTimestampBR } from '../../i18n/cases';
import { checklistKinds, checklistStatuses, checklistText as text, practiceAreas } from '../../i18n/crm';
import { CrmField, crmButton, crmField } from './Fields';

export interface ChecklistTemplateOption {
    id: number;
    name: string;
    practice_area: keyof typeof practiceAreas | null;
}

export type TemplateItem = {
    label: string;
    required: boolean;
    kind: keyof typeof checklistKinds;
};

type ChecklistItem = TemplateItem & {
    id: number;
    status: keyof typeof checklistStatuses;
    waiver_reason: string | null;
    status_at: string;
    status_by: string;
};

export interface IntakeChecklist {
    id: number;
    opportunity_id: number;
    name: string;
    items: ChecklistItem[];
}

function ItemStatusForm({ item }: { item: ChecklistItem }) {
    const id = `checklist-item-${item.id}`;
    const form = useForm({ status: item.status, waiver_reason: item.waiver_reason ?? '' });

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.patch(`/erp/crm/checklist-items/${item.id}`, { preserveScroll: true });
    }

    return (
        <details className="space-y-2">
            <summary className="w-fit cursor-pointer rounded-sm underline underline-offset-2">
                {text.updateStatus} · {item.label}
            </summary>
            <form className="max-w-md space-y-3" onSubmit={submit} aria-label={`${text.updateStatus} · ${item.label}`}>
                <CrmField id={`${id}-status`} label={text.status} error={form.errors.status}>
                    <select
                        id={`${id}-status`}
                        className={crmField}
                        value={form.data.status}
                        aria-invalid={Boolean(form.errors.status)}
                        aria-describedby={form.errors.status ? `${id}-status-error` : undefined}
                        onChange={(event) => {
                            const status = event.target.value as ChecklistItem['status'];
                            form.setData({
                                status,
                                waiver_reason: status === 'dispensado' ? form.data.waiver_reason : '',
                            });
                            form.clearErrors();
                        }}
                    >
                        {Object.entries(checklistStatuses).map(([value, label]) => (
                            <option key={value} value={value}>
                                {label}
                            </option>
                        ))}
                    </select>
                </CrmField>
                {form.data.status === 'dispensado' && (
                    <CrmField id={`${id}-reason`} label={text.reason} error={form.errors.waiver_reason}>
                        <p id={`${id}-reason-help`} className="text-sm text-slate-700">
                            {text.reasonHelp}
                        </p>
                        <input
                            id={`${id}-reason`}
                            className={crmField}
                            value={form.data.waiver_reason}
                            onChange={(event) => form.setData('waiver_reason', event.target.value)}
                            aria-invalid={Boolean(form.errors.waiver_reason)}
                            aria-describedby={`${id}-reason-help${form.errors.waiver_reason ? ` ${id}-reason-error` : ''}`}
                            maxLength={160}
                            required
                        />
                    </CrmField>
                )}
                <button type="submit" className={crmButton} disabled={form.processing}>
                    {text.save}
                </button>
                <p role="status">{form.recentlySuccessful ? text.statusSaved : ''}</p>
            </form>
        </details>
    );
}

export default function OpportunityChecklists({
    opportunityId,
    checklists,
    templates,
    canManage,
}: {
    opportunityId: number;
    checklists: IntakeChecklist[];
    templates: ChecklistTemplateOption[];
    canManage: boolean;
}) {
    const [templateId, setTemplateId] = useState('');
    const heading = `intake-checklists-${opportunityId}`;
    const selectId = `checklist-template-${opportunityId}`;

    return (
        <section className="space-y-3 rounded-lg bg-slate-50 p-3" aria-labelledby={heading}>
            <h4 id={heading} className="font-semibold">
                {text.checklists}
            </h4>
            {checklists.length === 0 && <p className="text-slate-700">{text.noChecklists}</p>}
            {checklists.map((checklist) => {
                const received = checklist.items.filter((item) => item.status === 'recebido').length;
                const waived = checklist.items.filter((item) => item.status === 'dispensado').length;
                return (
                    <div key={checklist.id} className="space-y-2 rounded-lg border border-slate-200 bg-white p-3">
                        <h5 className="font-semibold">{checklist.name}</h5>
                        <p aria-live="polite" className="text-slate-700">
                            {text.progress(received, checklist.items.length)}
                            {waived > 0 && ` · ${text.waived(waived)}`}
                        </p>
                        <ul className="divide-y divide-slate-200">
                            {checklist.items.map((item) => (
                                <li key={item.id} className="space-y-1 py-2">
                                    <p className="font-medium">{item.label}</p>
                                    <p className="text-slate-700">
                                        {checklistKinds[item.kind]} · {item.required ? text.required : text.optional} ·{' '}
                                        {checklistStatuses[item.status]}
                                    </p>
                                    {item.waiver_reason && (
                                        <p>
                                            {text.reason} · {item.waiver_reason}
                                        </p>
                                    )}
                                    <p className="text-xs text-slate-700">
                                        {text.updatedBy(item.status_by)} ·{' '}
                                        <time dateTime={item.status_at}>{formatTimestampBR(item.status_at)}</time>
                                    </p>
                                    {canManage && <ItemStatusForm item={item} />}
                                </li>
                            ))}
                        </ul>
                    </div>
                );
            })}
            {canManage &&
                (templates.length ? (
                    <Form
                        action={`/erp/crm/opportunities/${opportunityId}/checklists/${templateId}`}
                        method="post"
                        options={{ preserveScroll: true }}
                        onSuccess={() => setTemplateId('')}
                        className="flex flex-wrap items-end gap-3"
                    >
                        {({ processing, recentlySuccessful }) => (
                            <>
                                <CrmField id={selectId} label={text.apply}>
                                    <select
                                        id={selectId}
                                        className={crmField}
                                        value={templateId}
                                        onChange={(event) => setTemplateId(event.target.value)}
                                        required
                                    >
                                        <option value="">{text.selectTemplate}</option>
                                        {templates.map((template) => (
                                            <option key={template.id} value={template.id}>
                                                {template.name}
                                                {template.practice_area &&
                                                    ` · ${practiceAreas[template.practice_area]}`}
                                            </option>
                                        ))}
                                    </select>
                                </CrmField>
                                <button type="submit" className={crmButton} disabled={processing || !templateId}>
                                    {text.apply}
                                </button>
                                <p role="status">{recentlySuccessful ? text.applied : ''}</p>
                            </>
                        )}
                    </Form>
                ) : (
                    <p className="text-slate-700">{text.noTemplates}</p>
                ))}
        </section>
    );
}
