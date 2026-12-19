import type { InertiaFormProps } from '@inertiajs/react';

import { assistenteText as text } from '../../i18n/assistente';
import AssistenteAttachments from '../AssistenteAttachments';
import { Button, FormField, Select } from '../ui';

type AgentFormData = { prompt: string; routing_mode: string; attachments: File[] };
// Both agent forms share these three fields; extra fields (e.g. legal_case_id) are ignored here.
type AgentForm = Pick<InertiaFormProps<AgentFormData>, 'data' | 'errors' | 'processing'> & {
    setData: (key: 'routing_mode' | 'attachments', value: string | File[]) => void;
};

/** Routing mode, attachments and submit: the tail shared by the new-session and follow-up forms. */
export function AgentFormTail({
    form,
    sealed,
    submitLabel,
}: {
    form: AgentForm;
    sealed: boolean;
    submitLabel: string;
}) {
    return (
        <>
            <FormField label={text.routingModeLabel} id="routing_mode">
                <Select
                    name="routing_mode"
                    value={form.data.routing_mode}
                    onChange={(event) => form.setData('routing_mode', event.target.value)}
                    options={[...text.routingModeOptions]}
                />
            </FormField>
            <AssistenteAttachments
                files={form.data.attachments}
                onChange={(files) => form.setData('attachments', files)}
                disabled={form.processing}
                sealedBlocked={sealed}
                error={form.errors.attachments}
            />
            <Button type="submit" disabled={form.processing} className="self-start">
                {form.processing ? text.submitting : submitLabel}
            </Button>
        </>
    );
}
