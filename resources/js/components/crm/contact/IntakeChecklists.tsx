import { router, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { formatTimestampBR } from '../../../i18n/cases';
import { checklistKinds, checklistStatuses, checklistText as text, practiceAreas } from '../../../i18n/crm';
import { Swap } from '../../motion';
import { Badge, type BadgeTone, Button, Dialog, FormField, Input, Menu } from '../../ui';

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

type Status = keyof typeof checklistStatuses;

type ChecklistItem = TemplateItem & {
    id: number;
    status: Status;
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

const TONES: Record<Status, BadgeTone> = { pendente: 'warning', recebido: 'success', dispensado: 'neutral' };
const visitOptions = { preserveScroll: true, preserveState: true };

/** Required items that nobody has received or waived. */
export function pendingIn(checklists: IntakeChecklist[]): number {
    return checklists.flatMap(({ items }) => items).filter((item) => item.required && item.status === 'pendente')
        .length;
}

const WAIVER_FORM = 'waiver-form';

function WaiverForm({ item, onSaved }: { item: ChecklistItem; onSaved: () => void }) {
    const form = useForm({ status: 'dispensado', waiver_reason: item.waiver_reason ?? '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.patch(`/erp/crm/checklist-items/${item.id}`, { ...visitOptions, onSuccess: onSaved });
    };
    return (
        <form id={WAIVER_FORM} onSubmit={submit}>
            <FormField label={text.reason} hint={text.reasonHelp} error={form.errors.waiver_reason} required>
                <Input
                    value={form.data.waiver_reason}
                    onChange={(event) => form.setData('waiver_reason', event.target.value)}
                    maxLength={160}
                />
            </FormField>
        </form>
    );
}

function WaiverDialog({ item, onClose }: { item: ChecklistItem | null; onClose: () => void }) {
    const footer = (
        <>
            <Button variant="secondary" onClick={onClose}>
                {text.cancel}
            </Button>
            <Button type="submit" form={WAIVER_FORM}>
                {text.waiveItem}
            </Button>
        </>
    );
    return (
        <Dialog open={item !== null} onClose={onClose} title={text.waiveItem} description={item?.label} footer={footer}>
            {item && <WaiverForm item={item} onSaved={onClose} />}
        </Dialog>
    );
}

type RowProps = { item: ChecklistItem; canManage: boolean; onWaive: () => void };

function Actions({ item, onWaive }: Omit<RowProps, 'canManage'>) {
    const [busy, setBusy] = useState(false);
    const change = (status: Status) =>
        router.patch(
            `/erp/crm/checklist-items/${item.id}`,
            { status, waiver_reason: '' },
            { ...visitOptions, onStart: () => setBusy(true), onFinish: () => setBusy(false) },
        );
    return (
        <span className="ml-auto flex shrink-0 items-center gap-1">
            {item.status === 'pendente' && (
                <Button
                    size="sm"
                    variant="secondary"
                    loading={busy}
                    aria-label={`${text.receive}: ${item.label}`}
                    onClick={() => change('recebido')}
                >
                    {text.receive}
                </Button>
            )}
            <Menu
                label={`${text.updateStatus}: ${item.label}`}
                items={[
                    item.status === 'dispensado' && { label: text.receive, onSelect: () => change('recebido') },
                    item.status !== 'pendente' && { label: text.backToPending, onSelect: () => change('pendente') },
                    { label: `${text.waive}…`, onSelect: onWaive },
                ]}
            />
        </span>
    );
}

function ItemRow({ item, canManage, onWaive }: RowProps) {
    const by = `${text.updatedBy(item.status_by)}, ${formatTimestampBR(item.status_at)}`;
    const note = item.waiver_reason ? text.waivedFor(item.waiver_reason) : by;
    return (
        <li className="flex flex-wrap items-center gap-x-3 gap-y-1 py-2.5">
            <div className="min-w-0 flex-1 basis-48">
                <p className="text-sm text-foreground">
                    {item.label}
                    {!item.required && <span className="text-foreground-muted"> ({text.optional.toLowerCase()})</span>}
                </p>
                <p className="mt-0.5 text-xs text-foreground-muted" title={by}>
                    {checklistKinds[item.kind]} · {note}
                </p>
            </div>
            <Badge
                tone={
                    item.required ? TONES[item.status] : TONES[item.status === 'pendente' ? 'dispensado' : item.status]
                }
            >
                <Swap value={item.status}>{checklistStatuses[item.status]}</Swap>
            </Badge>
            {canManage && <Actions item={item} onWaive={onWaive} />}
        </li>
    );
}

function Checklist({ checklist, canManage }: { checklist: IntakeChecklist; canManage: boolean }) {
    const [waiving, setWaiving] = useState<ChecklistItem | null>(null);
    const { items } = checklist;
    const received = items.filter((item) => item.status === 'recebido').length;
    const waived = items.filter((item) => item.status === 'dispensado').length;
    const progress = [text.progress(received, items.length), waived > 0 && text.waived(waived)].filter(Boolean);
    return (
        <div>
            <div className="flex flex-wrap items-baseline justify-between gap-x-3">
                <h4 className="text-sm font-medium text-foreground">{checklist.name}</h4>
                <p aria-live="polite" className="text-xs text-foreground-muted tabular-nums">
                    <Swap value={progress.join()}>{progress.join(' · ')}</Swap>
                </p>
            </div>
            <ul className="divide-y divide-border">
                {items.map((item) => (
                    <ItemRow key={item.id} item={item} canManage={canManage} onWaive={() => setWaiving(item)} />
                ))}
            </ul>
            <WaiverDialog item={waiving} onClose={() => setWaiving(null)} />
        </div>
    );
}

type ApplyProps = { opportunityId: number; templates: ChecklistTemplateOption[] };

/** Choosing a template applies it. */
function ApplyTemplate({ opportunityId, templates }: ApplyProps) {
    const [busy, setBusy] = useState(false);
    const [notice, setNotice] = useState('');
    const apply = (id: number) =>
        router.post(
            `/erp/crm/opportunities/${opportunityId}/checklists/${id}`,
            {},
            {
                ...visitOptions,
                onStart: () => setBusy(true),
                onSuccess: () => setNotice(text.applied),
                onFinish: () => setBusy(false),
            },
        );
    return (
        <>
            <Menu
                label={text.apply}
                trigger={
                    <Button size="sm" variant="secondary" loading={busy}>
                        {text.apply}
                    </Button>
                }
                items={templates.map(({ id, name, practice_area }) => ({
                    label: practice_area ? `${name} · ${practiceAreas[practice_area]}` : name,
                    onSelect: () => apply(id),
                }))}
            />
            <p role="status" className="sr-only">
                {notice}
            </p>
        </>
    );
}

type ChecklistsProps = ApplyProps & { checklists: IntakeChecklist[]; canManage: boolean };

/** What the client still has to deliver for one opportunity. */
export function IntakeChecklists({ opportunityId, checklists, templates, canManage }: ChecklistsProps) {
    const heading = `intake-checklists-${opportunityId}`;
    return (
        <section aria-labelledby={heading} className="space-y-4">
            <div className="flex min-h-8 items-center justify-between gap-3">
                <h3 id={heading} className="text-sm font-semibold text-foreground">
                    {text.checklists}
                </h3>
                {canManage && templates.length > 0 && (
                    <ApplyTemplate opportunityId={opportunityId} templates={templates} />
                )}
            </div>
            {checklists.length === 0 && (
                <p className="text-sm text-foreground-muted">
                    {canManage && templates.length === 0 ? text.noTemplates : text.noChecklists}
                </p>
            )}
            {checklists.map((checklist) => (
                <Checklist key={checklist.id} checklist={checklist} canManage={canManage} />
            ))}
        </section>
    );
}
