import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { memoryPtBR as t } from '../../../../i18n/memory';
import { Button, Card, FormField, Input, Select, Textarea } from '../../../ui';
import { scopeOptions } from './types';

function useCreateMemory() {
    const form = useForm({ title: '', scope: 'firm', content: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post('/erp/juridico/memoria', { onSuccess: () => form.reset() });
    };
    return { form, submit };
}

function ContentField({ value, onChange }: { value: string; onChange: (value: string) => void }) {
    return (
        <FormField id="memory-content" label={t.contentLabel}>
            <Textarea
                required
                rows={3}
                maxLength={4000}
                value={value}
                placeholder={t.contentPlaceholder}
                onChange={(e) => onChange(e.target.value)}
            />
        </FormField>
    );
}

export function MemoryCreateForm() {
    const { form, submit } = useCreateMemory();
    return (
        <Card as="section" className="mb-8 p-5">
            <h2 className="mb-4 text-base font-semibold text-foreground">{t.addTitle}</h2>
            <form onSubmit={submit} className="space-y-4">
                <div className="grid gap-4 sm:grid-cols-3">
                    <FormField id="memory-title" label={t.titleLabel} className="sm:col-span-2">
                        <Input
                            required
                            maxLength={160}
                            value={form.data.title}
                            placeholder={t.titlePlaceholder}
                            onChange={(e) => form.setData('title', e.target.value)}
                        />
                    </FormField>
                    <FormField id="memory-scope" label={t.scopeLabel}>
                        <Select
                            value={form.data.scope}
                            onChange={(e) => form.setData('scope', e.target.value)}
                            options={scopeOptions}
                        />
                    </FormField>
                </div>
                <ContentField value={form.data.content} onChange={(content) => form.setData('content', content)} />
                <Button type="submit" disabled={form.processing}>
                    {form.processing ? t.saving : t.save}
                </Button>
            </form>
        </Card>
    );
}
