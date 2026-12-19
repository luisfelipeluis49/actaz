import { Form, type InertiaFormProps, useForm } from '@inertiajs/react';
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

type StatusForm = InertiaFormProps<{ status: ChecklistItem['status']; waiver_reason: string }>;

function StatusSelect({ id, form }: { id: string; form: StatusForm }) {
    return (
        <CrmField id={`${id}-status`} label={text.status} error={form.errors.status}>
            <select
                id={`${id}-status`}
                className={crmField}
                value={form.data.status}
                aria-invalid={Boolean(form.errors.status)}
                aria-describedby={form.errors.status ? `${id}-status-error` : undefined}
                onChange={(event) => {
                    const status = event.target.value as ChecklistItem['status'];
                    form.setData({ status, waiver_reason: status === 'dispensado' ? form.data.waiver_reason : '' });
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
    );
}

function WaiverReason({ id, form }: { id: string; form: StatusForm }) {
    return (
        <CrmField id={`${id}-reason`} label={text.reason} error={form.errors.waiver_reason}>
            <p id={`${id}-reason-help`} className="text-sm text-foreground-muted">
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
    );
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
            <summary className="ax-focus-ring w-fit cursor-pointer rounded-sm text-foreground underline underline-offset-2">
                {text.updateStatus} · {item.label}
            </summary>
            <form className="max-w-md space-y-3" onSubmit={submit} aria-label={`${text.updateStatus} · ${item.label}`}>
                <StatusSelect id={id} form={form} />
                {form.data.status === 'dispensado' && <WaiverReason id={id} form={form} />}
                <button type="submit" className={crmButton} disabled={form.processing}>
                    {text.save}
                </button>
                <p role="status" className="text-foreground-muted">
                    {form.recentlySuccessful ? text.statusSaved : ''}
                </p>
            </form>
        </details>
    );
}

function ChecklistItemRow({ item, canManage }: { item: ChecklistItem; canManage: boolean }) {
    return (
        <li className="space-y-1 py-2">
            <p className="font-medium text-foreground">{item.label}</p>
            <p className="text-foreground-muted">
                {checklistKinds[item.kind]} · {item.required ? text.required : text.optional} ·{' '}
                {checklistStatuses[item.status]}
            </p>
            {item.waiver_reason && (
                <p>
                    {text.reason} · {item.waiver_reason}
                </p>
            )}
            <p className="text-xs text-foreground-muted">
                {text.updatedBy(item.status_by)} ·{' '}
                <time dateTime={item.status_at}>{formatTimestampBR(item.status_at)}</time>
            </p>
            {canManage && <ItemStatusForm item={item} />}
        </li>
    );
}

function ChecklistCard({ checklist, canManage }: { checklist: IntakeChecklist; canManage: boolean }) {
    const received = checklist.items.filter((item) => item.status === 'recebido').length;
    const waived = checklist.items.filter((item) => item.status === 'dispensado').length;
    return (
        <div className="space-y-2 rounded-card border border-border bg-surface p-3">
            <h5 className="font-semibold text-foreground">{checklist.name}</h5>
            <p aria-live="polite" className="text-foreground-muted">
                {text.progress(received, checklist.items.length)}
                {waived > 0 && ` · ${text.waived(waived)}`}
            </p>
            <ul className="divide-y divide-border">
                {checklist.items.map((item) => (
                    <ChecklistItemRow key={item.id} item={item} canManage={canManage} />
                ))}
            </ul>
        </div>
    );
}

type TemplateSelectProps = {
    id: string;
    templates: ChecklistTemplateOption[];
    value: string;
    onChange: (value: string) => void;
};

function TemplateSelect({ id, templates, value, onChange }: TemplateSelectProps) {
    return (
        <CrmField id={id} label={text.apply}>
            <select
                id={id}
                className={crmField}
                value={value}
                onChange={(event) => onChange(event.target.value)}
                required
            >
                <option value="">{text.selectTemplate}</option>
                {templates.map((template) => (
                    <option key={template.id} value={template.id}>
                        {template.name}
                        {template.practice_area && ` · ${practiceAreas[template.practice_area]}`}
                    </option>
                ))}
            </select>
        </CrmField>
    );
}

function ApplyTemplateForm({
    opportunityId,
    templates,
}: {
    opportunityId: number;
    templates: ChecklistTemplateOption[];
}) {
    const [templateId, setTemplateId] = useState('');
    const selectId = `checklist-template-${opportunityId}`;
    return (
        <Form
            action={`/erp/crm/opportunities/${opportunityId}/checklists/${templateId}`}
            method="post"
            options={{ preserveScroll: true }}
            onSuccess={() => setTemplateId('')}
            className="flex flex-wrap items-end gap-3"
        >
            {({ processing, recentlySuccessful }) => (
                <>
                    <TemplateSelect id={selectId} templates={templates} value={templateId} onChange={setTemplateId} />
                    <button type="submit" className={crmButton} disabled={processing || !templateId}>
                        {text.apply}
                    </button>
                    <p role="status" className="text-foreground-muted">
                        {recentlySuccessful ? text.applied : ''}
                    </p>
                </>
            )}
        </Form>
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
    const heading = `intake-checklists-${opportunityId}`;
    return (
        <section
            className="space-y-3 rounded-card border border-border bg-surface-subtle p-3 text-foreground"
            aria-labelledby={heading}
        >
            <h4 id={heading} className="font-semibold">
                {text.checklists}
            </h4>
            {checklists.length === 0 && <p className="text-foreground-muted">{text.noChecklists}</p>}
            {checklists.map((checklist) => (
                <ChecklistCard key={checklist.id} checklist={checklist} canManage={canManage} />
            ))}
            {canManage &&
                (templates.length ? (
                    <ApplyTemplateForm opportunityId={opportunityId} templates={templates} />
                ) : (
                    <p className="text-foreground-muted">{text.noTemplates}</p>
                ))}
        </section>
    );
}
