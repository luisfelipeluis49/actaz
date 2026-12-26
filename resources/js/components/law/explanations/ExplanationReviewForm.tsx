import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Button, FormField, Notice, Textarea, useConfirm } from '@/components/ui';

import { explanationText } from '../../../i18n/caseActExplanations';
import { unreadableText } from '../../../i18n/unreadable';
import CheckLine from '../cases/CheckLine';
import { FormEnd } from '../cases/FormFromButton';
import type { CaseActExplanationView } from './types';

const t = explanationText.review;

type ApproveData = { approved_text: string; publish_to_portal: boolean; send_whatsapp: boolean };
type ReviewErrors = Record<string, string | undefined>;

function Alert({ messages }: { messages: (string | undefined)[] }) {
    const shown = [...new Set(messages.filter(Boolean))];
    if (shown.length === 0) return null;
    return (
        <Notice tone="danger" role="alert">
            {shown.join(' ')}
        </Notice>
    );
}

function fallbackErrorMessages(errors: ReviewErrors, skipKeys: string[] = []): string[] {
    return Object.entries(errors)
        .filter(([key, msg]) => !skipKeys.includes(key) && Boolean(msg))
        .map(([, msg]) => msg as string);
}

type Props = { caseId: number; explanation: CaseActExplanationView; onDone: () => void };

/** Asks first: a rejected explanation cannot be opened again. */
function useReject({ caseId, explanation, onDone }: Props) {
    const form = useForm<Record<string, never>>({});
    const confirm = useConfirm();
    const reject = async () => {
        const sure = await confirm({
            title: t.rejectTitle,
            description: t.rejectConfirm,
            confirmLabel: t.reject,
            tone: 'danger',
        });
        if (!sure) return;
        // The revision on the screen, so a stale tab gets the server's 409.
        form.transform(() => ({ revision: explanation.revision }));
        form.post(`/erp/juridico/cases/${caseId}/explicacoes/${explanation.id}/rejeitar`, {
            preserveScroll: true,
            onSuccess: onDone,
        });
    };
    return { reject, rejecting: form.processing, errors: form.errors as ReviewErrors };
}

type Channel = 'publish_to_portal' | 'send_whatsapp';

/** Delivery channels: the Client Portal (default on for drafts) and WhatsApp (opt-in only, default off). */
function ChannelFields({
    data,
    canSendWhatsapp,
    setChannel,
}: {
    data: ApproveData;
    canSendWhatsapp: boolean;
    setChannel: (field: Channel, value: boolean) => void;
}) {
    return (
        <fieldset className="grid gap-3 sm:grid-cols-2">
            <legend className="mb-2 text-sm font-medium text-foreground">{t.channelsLegend}</legend>
            <CheckLine
                name="publish_to_portal"
                checked={data.publish_to_portal}
                onChange={(value) => setChannel('publish_to_portal', value)}
            >
                {t.publish}
            </CheckLine>
            {canSendWhatsapp ? (
                <CheckLine
                    name="send_whatsapp"
                    checked={data.send_whatsapp}
                    onChange={(value) => setChannel('send_whatsapp', value)}
                    hint={t.whatsappHint}
                >
                    {t.whatsapp}
                </CheckLine>
            ) : (
                <p className="text-sm text-foreground-muted">{t.portalOnly}</p>
            )}
        </fieldset>
    );
}

/** The approve form state; the payload always carries the revision of the latest render. */
function useApproveForm({ caseId, explanation, onDone }: Props) {
    const form = useForm<ApproveData>({
        approved_text: explanation.text_unreadable ? '' : (explanation.approved_text ?? explanation.draft_text),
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
        form.post(`/erp/juridico/cases/${caseId}/explicacoes/${explanation.id}/aprovar`, {
            preserveScroll: true,
            onSuccess: onDone,
        });
    };
    return { form, errors, approve };
}

function RejectButton(props: { onClick: () => void; loading: boolean }) {
    return (
        <Button {...props} variant="ghost" size="sm" className="text-danger!" loadingLabel={t.rejecting}>
            {t.reject}
        </Button>
    );
}

/** Editable review of a draft (or a not-yet-sent approval): the lawyer edits the text, picks channels and approves. */
export default function ExplanationReviewForm(props: Props) {
    const { form, errors, approve } = useApproveForm(props);
    const { reject, rejecting, errors: rejectErrors } = useReject(props);
    const { data, setData, processing } = form;
    return (
        <form onSubmit={approve} noValidate className="space-y-4" data-review-form={props.explanation.id}>
            <FormField
                label={t.textLabel}
                hint={props.explanation.text_unreadable ? unreadableText.replaceHint : t.textHint}
                error={errors.approved_text}
                required
            >
                <Textarea
                    name="approved_text"
                    rows={6}
                    maxLength={4000}
                    value={data.approved_text}
                    onChange={(event) => setData('approved_text', event.target.value)}
                />
            </FormField>
            <ChannelFields data={data} canSendWhatsapp={props.explanation.can_send_whatsapp} setChannel={setData} />
            <Alert messages={fallbackErrorMessages(errors, ['approved_text'])} />
            <Alert messages={fallbackErrorMessages(rejectErrors)} />
            <FormEnd onCancel={props.onDone} start={<RejectButton onClick={reject} loading={rejecting} />}>
                <Button type="submit" size="sm" loading={processing} loadingLabel={t.approving}>
                    {data.send_whatsapp ? t.approveAndSend : t.approve}
                </Button>
            </FormEnd>
        </form>
    );
}
