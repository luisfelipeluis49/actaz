import { useId } from 'react';

import { publicApiText } from '../../../i18n/publicApi';
import { FormField, Input } from '../../ui';
import { checkClass, mutedText } from '../AdmUi';
import { ChoiceGroup } from './ChoiceGroup';
import type { EventOption, FieldErrors } from './types';

const t = publicApiText.webhooks;

export type WebhookDraft = { name: string; url: string; events: string[]; active: boolean };

export const EMPTY_WEBHOOK: WebhookDraft = { name: '', url: '', events: [], active: true };

/** Client-side checks mirroring the server (the server still runs the SSRF guard on the URL). */
export function validateWebhook(draft: WebhookDraft): FieldErrors {
    const errors: FieldErrors = {};
    if (draft.name.trim() === '') errors.name = t.nameRequired;
    if (!/^https:\/\/\S+$/i.test(draft.url.trim())) errors.url = t.urlInvalid;
    if (draft.events.length === 0) errors.events = t.eventsRequired;
    return errors;
}

type Props = {
    draft: WebhookDraft;
    setDraft: (next: WebhookDraft) => void;
    errors: FieldErrors;
    events: EventOption[];
    /** The edit dialog also toggles `active`; creation always starts active. */
    withActive?: boolean;
};

export function WebhookFields({ draft, setDraft, errors, events, withActive = false }: Props) {
    return (
        <>
            <FormField label={t.name} error={errors.name} required>
                <Input
                    name="name"
                    value={draft.name}
                    maxLength={120}
                    autoComplete="off"
                    required
                    onChange={(e) => setDraft({ ...draft, name: e.target.value })}
                />
            </FormField>
            <FormField label={t.url} hint={t.urlHint} error={errors.url} required>
                <Input
                    name="url"
                    type="url"
                    inputMode="url"
                    placeholder="https://"
                    value={draft.url}
                    maxLength={2048}
                    required
                    onChange={(e) => setDraft({ ...draft, url: e.target.value })}
                />
            </FormField>
            <ChoiceGroup
                name="events"
                legend={t.events}
                hint={t.eventsHint}
                emptyText={t.noEvents}
                choices={events}
                value={draft.events}
                error={errors.events}
                onChange={(next) => setDraft({ ...draft, events: next })}
            />
            {withActive && <ActiveToggle draft={draft} setDraft={setDraft} />}
        </>
    );
}

function ActiveToggle({ draft, setDraft }: Pick<Props, 'draft' | 'setDraft'>) {
    const id = useId();
    return (
        <div className="flex items-start gap-3">
            <input
                id={id}
                type="checkbox"
                name="active"
                checked={draft.active}
                onChange={(e) => setDraft({ ...draft, active: e.target.checked })}
                aria-describedby={`${id}-hint`}
                className={`${checkClass} mt-0.5`}
            />
            <div>
                <label htmlFor={id} className="text-sm font-medium text-foreground">
                    {t.active}
                </label>
                <p id={`${id}-hint`} className={mutedText}>
                    {t.activeHint}
                </p>
            </div>
        </div>
    );
}
