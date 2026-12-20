import { useForm } from '@inertiajs/react';

import { assistenteText as text } from '../../i18n/assistente';
import { Card, FormField, Select, Textarea } from '../ui';
import { AgentFormTail } from './FormFields';
import { type LegalWorkflowCatalogItem, LegalWorkflowPicker } from './LegalWorkflowPicker';

export interface CasePickerItem {
    id: number;
    label: string;
    is_sealed: boolean;
}

type NewSessionData = {
    prompt: string;
    legal_case_id: string;
    workflow_key: string;
    routing_mode: string;
    attachments: File[];
};

/** Free-form sessions omit `workflow_key`; attachments only go when present (multipart). */
function submitPayload({ attachments, workflow_key, ...rest }: NewSessionData) {
    return {
        ...rest,
        ...(workflow_key ? { workflow_key } : {}),
        ...(attachments.length > 0 ? { attachments } : {}),
    };
}

function useNewSessionForm(cases: CasePickerItem[]) {
    const form = useForm<NewSessionData>({
        prompt: '',
        legal_case_id: '',
        workflow_key: '',
        routing_mode: 'automatico',
        attachments: [],
    });
    const submit = (event: React.FormEvent) => {
        event.preventDefault();
        form.transform(submitPayload);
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
    const selectWorkflow = (workflow: LegalWorkflowCatalogItem | null) =>
        form.setData((prev) => ({
            ...prev,
            workflow_key: workflow?.key ?? '',
            prompt: workflow && prev.prompt.trim() === '' ? workflow.default_prompt_hint : prev.prompt,
        }));
    const selectedCase = cases.find((item) => String(item.id) === form.data.legal_case_id);
    return {
        form,
        submit,
        selectCase,
        selectWorkflow,
        sealedSelected: Boolean(selectedCase?.is_sealed),
    };
}

export interface NewSessionFormProps {
    cases: CasePickerItem[];
    workflowsEnabled?: boolean;
    workflows?: LegalWorkflowCatalogItem[];
}

function PromptField(props: { value: string; error?: string; onChange: (value: string) => void }) {
    return (
        <FormField label={text.promptLabel} id="prompt" error={props.error}>
            <Textarea
                name="prompt"
                rows={3}
                required
                minLength={3}
                maxLength={4000}
                value={props.value}
                onChange={(event) => props.onChange(event.target.value)}
                placeholder={text.promptPlaceholder}
            />
        </FormField>
    );
}

export function NewSessionForm({ cases, workflowsEnabled = false, workflows = [] }: NewSessionFormProps) {
    const { form, submit, selectCase, selectWorkflow, sealedSelected } = useNewSessionForm(cases);
    return (
        <Card as="section" aria-labelledby="new-session-heading" className="p-5">
            <h2 id="new-session-heading" className="mb-3 text-base font-semibold text-foreground">
                {text.newSessionTitle}
            </h2>
            <form onSubmit={submit} className="flex flex-col gap-4">
                {workflows.length > 0 && (
                    <LegalWorkflowPicker
                        workflows={workflows}
                        enabled={workflowsEnabled}
                        selectedKey={form.data.workflow_key}
                        onSelect={selectWorkflow}
                        error={form.errors.workflow_key}
                    />
                )}
                <PromptField
                    value={form.data.prompt}
                    error={form.errors.prompt}
                    onChange={(value) => form.setData('prompt', value)}
                />
                <FormField label={text.caseLabel} id="legal_case_id" error={form.errors.legal_case_id}>
                    <Select
                        name="legal_case_id"
                        value={form.data.legal_case_id}
                        onChange={(event) => selectCase(event.target.value)}
                        placeholder={text.caseNone}
                        options={cases.map((item) => ({
                            value: String(item.id),
                            label: item.label,
                        }))}
                    />
                </FormField>
                <AgentFormTail form={form} sealed={sealedSelected} submitLabel={text.submitSession} />
            </form>
        </Card>
    );
}
