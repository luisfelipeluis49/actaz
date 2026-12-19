import { type FormEvent, useState } from 'react';

import { publicApiText } from '../../../i18n/publicApi';
import { Button, Card, CardContent, CardHeader, CardTitle } from '../../ui';
import type { EventOption } from './types';
import { useSubmit } from './useSubmit';
import { EMPTY_WEBHOOK, validateWebhook, type WebhookDraft, WebhookFields } from './WebhookFields';

const t = publicApiText.webhooks;

/** Exactly the fields of `CreateWebhookInput` (deny_unknown_fields: no `active`). */
export function createWebhookPayload(draft: WebhookDraft) {
    return { name: draft.name.trim(), url: draft.url.trim(), events: draft.events };
}

export function WebhookCreateForm({ events }: { events: EventOption[] }) {
    const [draft, setDraft] = useState<WebhookDraft>(EMPTY_WEBHOOK);
    const { submit, processing, errors, setErrors } = useSubmit();
    const onSubmit = (event: FormEvent) => {
        event.preventDefault();
        const local = validateWebhook(draft);
        if (Object.keys(local).length > 0) return setErrors(local);
        submit('post', '/adm/api/webhooks', createWebhookPayload(draft), () => setDraft(EMPTY_WEBHOOK));
    };
    return (
        <Card as="section" aria-labelledby="webhook-create-title">
            <CardHeader>
                <CardTitle as="h3" id="webhook-create-title">
                    {t.createTitle}
                </CardTitle>
            </CardHeader>
            <CardContent>
                <form onSubmit={onSubmit} noValidate className="space-y-4" data-form="webhook">
                    <WebhookFields draft={draft} setDraft={setDraft} errors={errors} events={events} />
                    <Button type="submit" loading={processing} loadingLabel={t.submitting}>
                        {t.submit}
                    </Button>
                </form>
            </CardContent>
        </Card>
    );
}
