import { useForm } from '@inertiajs/react';

import { assistenteText as text } from '../../i18n/assistente';
import { Card, FormField, Select, Textarea } from '../ui';
import { AgentFormTail } from './FormFields';

export interface CasePickerItem {
    id: number;
    label: string;
    is_sealed: boolean;
}

function useNewSessionForm(cases: CasePickerItem[]) {
    const form = useForm({ prompt: '', legal_case_id: '', routing_mode: 'automatico', attachments: [] as File[] });
    const submit = (event: React.FormEvent) => {
        event.preventDefault();
        form.transform(({ attachments, ...rest }) => (attachments.length > 0 ? { ...rest, attachments } : rest));
        form.post('/erp/juridico/agentes', {
            forceFormData: form.data.attachments.length > 0,
            onSuccess: () => form.reset(),
        });
    };
    const selectCase = (nextId: string) => {
        const nextCase = cases.find((item) => String(item.id) === nextId);
        form.setData((prev) => ({
            ...prev,
            legal_case_id: nextId,
            attachments: nextCase?.is_sealed ? [] : prev.attachments,
        }));
    };
    const selectedCase = cases.find((item) => String(item.id) === form.data.legal_case_id);
    return { form, submit, selectCase, sealedSelected: Boolean(selectedCase?.is_sealed) };
}

export function NewSessionForm({ cases }: { cases: CasePickerItem[] }) {
    const { form, submit, selectCase, sealedSelected } = useNewSessionForm(cases);
    return (
        <Card as="section" aria-labelledby="new-session-heading" className="p-5">
            <h2 id="new-session-heading" className="mb-3 text-base font-semibold text-foreground">
                {text.newSessionTitle}
            </h2>
            <form onSubmit={submit} className="flex flex-col gap-4">
                <FormField label={text.promptLabel} id="prompt" error={form.errors.prompt}>
                    <Textarea
                        name="prompt"
                        rows={3}
                        required
                        minLength={3}
                        maxLength={4000}
                        value={form.data.prompt}
                        onChange={(event) => form.setData('prompt', event.target.value)}
                        placeholder={text.promptPlaceholder}
                    />
                </FormField>
                <FormField label={text.caseLabel} id="legal_case_id">
                    <Select
                        name="legal_case_id"
                        value={form.data.legal_case_id}
                        onChange={(event) => selectCase(event.target.value)}
                        placeholder={text.caseNone}
                        options={cases.map((item) => ({ value: String(item.id), label: item.label }))}
                    />
                </FormField>
                <AgentFormTail form={form} sealed={sealedSelected} submitLabel={text.submitSession} />
            </form>
        </Card>
    );
}
