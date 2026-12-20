import { useForm } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useId } from 'react';

import { explanationText } from '../../../i18n/caseActExplanations';
import { Button, FormField, Textarea } from '../../ui';
import type { CaseActExplanationView } from './types';

const t = explanationText.review;

type ApproveData = { approved_text: string; publish_to_portal: boolean; send_whatsapp: boolean };
type ReviewErrors = Record<string, string | undefined>;

function Checkbox({
    checked,
    onChange,
    name,
    children,
}: {
    checked: boolean;
    onChange: (checked: boolean) => void;
    name: string;
    children: ReactNode;
}) {
    const id = useId();
    return (
        <div className="flex items-start gap-2 text-sm text-foreground">
            <input
                id={id}
                name={name}
                type="checkbox"
                className="ax-focus-ring mt-0.5 size-4 shrink-0 accent-primary"
                checked={checked}
                onChange={(e) => onChange(e.target.checked)}
            />
            <label htmlFor={id}>{children}</label>
        </div>
    );
}

function Alert({ messages }: { messages: (string | undefined)[] }) {
    const shown = [...new Set(messages.filter(Boolean))];
    if (shown.length === 0) return null;
    return (
        <p role="alert" className="text-sm font-medium text-danger">
            {shown.join(' ')}
        </p>
    );
}

function fallbackErrorMessages(errors: ReviewErrors, skipKeys: string[] = []): string[] {
    return Object.entries(errors)
        .filter(([key, msg]) => !skipKeys.includes(key) && Boolean(msg))
        .map(([, msg]) => msg as string);
}

function RejectButton({ caseId, explanation }: { caseId: number; explanation: CaseActExplanationView }) {
    const form = useForm<Record<string, never>>({});
    const errors = form.errors as ReviewErrors;
    const reject = () => {
        if (!window.confirm(t.rejectConfirm)) return;
        // Always the revision of the latest render, so a stale tab gets the server's 409.
        form.transform(() => ({ revision: explanation.revision }));
        form.post(`/erp/juridico/cases/${caseId}/explicacoes/${explanation.id}/rejeitar`, { preserveScroll: true });
    };
    return (
        <>
            <Button type="button" variant="secondary" onClick={reject} disabled={form.processing}>
                {form.processing ? t.rejecting : t.reject}
            </Button>
            <Alert messages={fallbackErrorMessages(errors)} />
        </>
    );
}

type Channel = 'publish_to_portal' | 'send_whatsapp';

/** Delivery channels: the Client Portal (default on for drafts) and WhatsApp (opt-in only, default off). */
function ChannelFields({
    data,
    setChannel,
}: {
    data: ApproveData;
    setChannel: (field: Channel, value: boolean) => void;
}) {
    return (
        <fieldset className="space-y-2">
            <legend className="sr-only">{t.channelsLegend}</legend>
            <Checkbox
                name="publish_to_portal"
                checked={data.publish_to_portal}
                onChange={(v) => setChannel('publish_to_portal', v)}
            >
                {t.publish}
            </Checkbox>
            <Checkbox
                name="send_whatsapp"
                checked={data.send_whatsapp}
                onChange={(v) => setChannel('send_whatsapp', v)}
            >
                {t.whatsapp}
            </Checkbox>
        </fieldset>
    );
}

type Props = { caseId: number; explanation: CaseActExplanationView };

/** The approve form state; the payload always carries the revision of the latest render. */
function useApproveForm({ caseId, explanation }: Props) {
    const form = useForm<ApproveData>({
        approved_text: explanation.approved_text ?? explanation.draft_text,
        publish_to_portal: explanation.status === 'draft' ? true : explanation.portal_visible,
        send_whatsapp: false,
    });
    const errors = form.errors as ReviewErrors;

    const approve = (event: FormEvent) => {
        event.preventDefault();
        if (form.data.approved_text.trim() === '') {
            form.setError('approved_text', t.textRequired);
            return;
        }
        form.clearErrors();
        form.transform((data) => ({ ...data, revision: explanation.revision }));
        form.post(`/erp/juridico/cases/${caseId}/explicacoes/${explanation.id}/aprovar`, { preserveScroll: true });
    };
    return { form, errors, approve };
}

/** Editable review of a draft (or a not-yet-sent approval): the lawyer edits the text, picks channels and approves. */
export default function ExplanationReviewForm({ caseId, explanation }: Props) {
    const { form, errors, approve } = useApproveForm({ caseId, explanation });
    return (
        <form onSubmit={approve} noValidate className="mt-3 space-y-3" data-review-form={explanation.id}>
            <FormField label={t.textLabel} hint={t.textHint} error={errors.approved_text} required>
                <Textarea
                    name="approved_text"
                    rows={6}
                    maxLength={4000}
                    value={form.data.approved_text}
                    onChange={(e) => form.setData('approved_text', e.target.value)}
                />
            </FormField>
            <ChannelFields data={form.data} setChannel={(field, value) => form.setData(field, value)} />
            <Alert messages={fallbackErrorMessages(errors, ['approved_text'])} />
            <div className="flex flex-wrap items-start gap-2">
                <Button type="submit" disabled={form.processing}>
                    {form.processing ? t.approving : form.data.send_whatsapp ? t.approveAndSend : t.approve}
                </Button>
                <RejectButton caseId={caseId} explanation={explanation} />
            </div>
        </form>
    );
}
