import { useForm } from '@inertiajs/react';
import { type FormEvent, type KeyboardEvent, useId } from 'react';

import { formatTimestampBR } from '../../i18n/cases';
import { chatText as text } from '../../i18n/crm-inbox';
import { whatsappText } from '../../i18n/whatsapp';
import { Reveal } from '../motion';
import { Button, Notice } from '../ui';
import { isoOf } from './dates';
import { CrmIcon } from './icons';
import { templateRefusal, TemplateComposer } from './WhatsappTemplateComposer';
import type { ThreadItem, WhatsappTemplate } from './whatsapp-types';

/** Enter sends, as on WhatsApp itself; with Shift it breaks the line. */
function sendOnEnter(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return;
    event.preventDefault();
    event.currentTarget.form?.requestSubmit();
}

function useReply(thread: ThreadItem) {
    const form = useForm({ body: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        if (form.processing) return;
        const onSuccess = () => form.reset('body');
        form.post(`/erp/crm/whatsapp/${thread.id}/reply`, { preserveScroll: true, preserveState: true, onSuccess });
    }
    return { form, submit };
}

function ReplyForm({ thread }: { thread: ThreadItem }) {
    const { form, submit } = useReply(thread);
    const errorId = useId();
    const { body: error } = form.errors;
    return (
        <form onSubmit={submit}>
            <div className="flex items-end gap-2">
                <textarea
                    value={form.data.body}
                    onChange={(event) => form.setData('body', event.target.value)}
                    onKeyDown={sendOnEnter}
                    rows={1}
                    maxLength={4096}
                    required
                    title={text.keys}
                    placeholder={whatsappText.inbox.replyPlaceholder}
                    aria-label={whatsappText.inbox.replyPlaceholder}
                    aria-invalid={error ? true : undefined}
                    aria-describedby={error ? errorId : undefined}
                    className="ax-focus-ring field-sizing-content max-h-40 min-h-10 min-w-0 flex-1 resize-none rounded-[1.25rem] border border-border-strong bg-input px-4 py-2 text-sm leading-relaxed text-foreground placeholder:text-foreground-muted"
                />
                <Button type="submit" loading={form.processing} aria-label={text.send} className="w-10 !px-0">
                    {!form.processing && <CrmIcon name="send" className="size-[1.125rem]" />}
                </Button>
            </div>
            {error && (
                <Reveal>
                    <p id={errorId} role="alert" className="pt-1.5 text-sm font-medium text-danger">
                        {error}
                    </p>
                </Reveal>
            )}
        </form>
    );
}

/** What may be sent now: a free answer inside the 24 hours, a reviewed template at any time, or nothing. */
export function ReplyArea({ thread, templates }: { thread: ThreadItem; templates: WhatsappTemplate[] }) {
    const { opted_out, window_open, window_expires_at } = thread;
    const refusal = templateRefusal(thread);
    const { inbox } = whatsappText;
    if (opted_out) {
        return (
            <Notice tone="danger" title={inbox.replyDisabledOptOut}>
                <span data-template-disabled>{refusal}</span>
            </Notice>
        );
    }
    const template = refusal ? (
        <p data-template-disabled className="text-xs text-foreground-muted">
            {refusal}
        </p>
    ) : (
        <TemplateComposer thread={thread} templates={templates} quiet={window_open} />
    );
    if (!window_open) {
        return (
            <div className="flex flex-wrap items-center justify-between gap-3">
                <p className="min-w-0 flex-1 basis-64 text-sm text-foreground-muted">{inbox.replyDisabledWindow}</p>
                {template}
            </div>
        );
    }
    return (
        <div className="space-y-2">
            <ReplyForm thread={thread} />
            <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
                {template}
                {window_expires_at && (
                    <p className="ml-auto text-xs text-foreground-muted">
                        {text.replyUntil(formatTimestampBR(isoOf(window_expires_at)))}
                    </p>
                )}
            </div>
        </div>
    );
}
