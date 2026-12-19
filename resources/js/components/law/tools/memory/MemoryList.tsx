import { router, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { formatTimestampBR } from '../../../../i18n/cases';
import { memoryPtBR as t } from '../../../../i18n/memory';
import { Badge, Button, Card, Input, Select, Textarea } from '../../../ui';
import { type MemoryRow, scopeLabel, scopeOptions } from './types';

function useEditMemory(item: MemoryRow, onDone: () => void) {
    const form = useForm({ title: item.title, scope: item.scope as string, content: item.content });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.put(`/erp/juridico/memoria/${item.id}`, { onSuccess: onDone });
    };
    return { form, submit };
}

function EditMemoryForm({ item, onDone }: { item: MemoryRow; onDone: () => void }) {
    const { form, submit } = useEditMemory(item, onDone);
    return (
        <form onSubmit={submit} className="space-y-3">
            <div className="grid gap-3 sm:grid-cols-3">
                <Input
                    aria-label={t.titleLabel}
                    required
                    maxLength={160}
                    value={form.data.title}
                    onChange={(e) => form.setData('title', e.target.value)}
                    className="sm:col-span-2"
                />
                <Select
                    aria-label={t.scopeLabel}
                    value={form.data.scope}
                    onChange={(e) => form.setData('scope', e.target.value)}
                    options={scopeOptions}
                />
            </div>
            <Textarea
                aria-label={t.contentLabel}
                required
                rows={3}
                maxLength={4000}
                value={form.data.content}
                onChange={(e) => form.setData('content', e.target.value)}
            />
            <div className="flex gap-2">
                <Button type="submit" disabled={form.processing}>
                    {t.saveChanges}
                </Button>
                <Button variant="secondary" onClick={onDone}>
                    {t.cancel}
                </Button>
            </div>
        </form>
    );
}

function removeEntry(row: MemoryRow) {
    if (window.confirm(t.removeConfirm(row.title))) {
        router.delete(`/erp/juridico/memoria/${row.id}`);
    }
}

function MemoryView({ item, onEdit }: { item: MemoryRow; onEdit: () => void }) {
    return (
        <div className="flex flex-wrap items-start justify-between gap-4">
            <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                    <span className="font-medium text-foreground">{item.title}</span>
                    <Badge>{scopeLabel(item.scope)}</Badge>
                </div>
                <p className="mt-1 text-xs text-foreground-muted">{formatTimestampBR(item.created_at)}</p>
                <p className="mt-2 text-sm whitespace-pre-wrap text-foreground">{item.content}</p>
            </div>
            {item.can_manage && (
                <div className="flex gap-2">
                    <Button size="sm" variant="secondary" onClick={onEdit}>
                        {t.edit}
                    </Button>
                    <Button size="sm" variant="secondary" className="text-danger" onClick={() => removeEntry(item)}>
                        {t.remove}
                    </Button>
                </div>
            )}
        </div>
    );
}

export function MemoryList({ memories }: { memories: MemoryRow[] }) {
    const [editingId, setEditingId] = useState<number | null>(null);
    return (
        <Card as="section" className="p-5">
            <h2 className="mb-4 text-base font-semibold text-foreground">{t.approvedTitle}</h2>
            {memories.length === 0 ? (
                <p className="text-sm text-foreground-muted">{t.approvedEmpty}</p>
            ) : (
                <ul className="divide-y divide-border">
                    {memories.map((item) => (
                        <li key={item.id} className="py-4 first:pt-0 last:pb-0">
                            {editingId === item.id ? (
                                <EditMemoryForm item={item} onDone={() => setEditingId(null)} />
                            ) : (
                                <MemoryView item={item} onEdit={() => setEditingId(item.id)} />
                            )}
                        </li>
                    ))}
                </ul>
            )}
        </Card>
    );
}
