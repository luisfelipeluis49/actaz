import { type FormEvent, useState } from 'react';

import { publicApiText } from '../../../i18n/publicApi';
import { Button, Dialog } from '../../ui';
import type { EventOption, WebhookRow } from './types';
import { useSubmit } from './useSubmit';
import { validateWebhook, type WebhookDraft, WebhookFields } from './WebhookFields';

const t = publicApiText.webhooks;

/** Exactly the fields of `UpdateWebhookInput` (deny_unknown_fields; `active` is required). */
export function updateWebhookPayload(draft: WebhookDraft) {
    return { name: draft.name.trim(), url: draft.url.trim(), events: draft.events, active: draft.active };
}

type Props = { webhook: WebhookRow; events: EventOption[]; onClose: () => void };

/** Mounted per webhook (keyed by id) so the draft always starts from the saved values. */
export function WebhookEditDialog({ webhook, events, onClose }: Props) {
    const [draft, setDraft] = useState<WebhookDraft>({
        name: webhook.name,
        url: webhook.url,
        events: webhook.events,
        active: webhook.active,
    });
    const { submit, processing, errors, setErrors } = useSubmit();
    const formId = `webhook-edit-${webhook.id}`;
    const onSubmit = (event: FormEvent) => {
        event.preventDefault();
        const local = validateWebhook(draft);
        if (Object.keys(local).length > 0) return setErrors(local);
        submit('patch', `/adm/api/webhooks/${webhook.id}`, updateWebhookPayload(draft), onClose);
    };
    return (
        <Dialog
            open
            onClose={onClose}
            title={t.editTitle}
            size="lg"
            closeOnBackdrop={false}
            footer={<EditFooter formId={formId} processing={processing} onClose={onClose} />}
        >
            <form id={formId} onSubmit={onSubmit} noValidate className="space-y-4" data-form="webhook-edit">
                <WebhookFields draft={draft} setDraft={setDraft} errors={errors} events={events} withActive />
            </form>
        </Dialog>
    );
}

function EditFooter({ formId, processing, onClose }: { formId: string; processing: boolean; onClose: () => void }) {
    return (
        <>
            <Button variant="secondary" onClick={onClose} disabled={processing}>
                {publicApiText.cancel}
            </Button>
            <Button type="submit" form={formId} loading={processing} loadingLabel={t.saving}>
                {t.save}
            </Button>
        </>
    );
}
