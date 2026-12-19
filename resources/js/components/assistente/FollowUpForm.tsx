import { useForm } from '@inertiajs/react';

import { assistenteText as text } from '../../i18n/assistente';
import { Card, Textarea } from '../ui';
import { AgentFormTail } from './FormFields';

function useFollowUpForm(sessionId: number) {
    const form = useForm({ prompt: '', routing_mode: 'automatico', attachments: [] as File[] });
    const submit = (event: React.FormEvent) => {
        event.preventDefault();
        form.transform(({ attachments, ...rest }) => (attachments.length > 0 ? { ...rest, attachments } : rest));
        form.post(`/erp/juridico/agentes/${sessionId}/runs`, {
            forceFormData: form.data.attachments.length > 0,
            onSuccess: () => form.reset(),
        });
    };
    return { form, submit };
}

export function FollowUpForm({ sessionId, sealed }: { sessionId: number; sealed: boolean }) {
    const { form, submit } = useFollowUpForm(sessionId);
    return (
        <Card as="section" aria-labelledby="followup-heading" className="p-5">
            <h2 id="followup-heading" className="mb-3 text-base font-semibold text-foreground">
                {text.followUpTitle}
            </h2>
            <form onSubmit={submit} className="flex flex-col gap-3">
                <Textarea
                    id="prompt"
                    name="prompt"
                    rows={2}
                    required
                    minLength={3}
                    maxLength={4000}
                    value={form.data.prompt}
                    onChange={(event) => form.setData('prompt', event.target.value)}
                    placeholder={text.promptPlaceholder}
                    aria-label={text.promptLabel}
                    aria-invalid={form.errors.prompt ? true : undefined}
                />
                {form.errors.prompt && (
                    <p role="alert" className="text-sm text-danger">
                        {form.errors.prompt}
                    </p>
                )}
                <AgentFormTail form={form} sealed={sealed} submitLabel={text.followUpSubmit} />
            </form>
        </Card>
    );
}
