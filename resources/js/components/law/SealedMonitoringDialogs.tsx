import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Button, Dialog, FormField, Textarea } from '@/components/ui';

import { processMonitoringPtBR } from '../../i18n/process-monitoring';

const t = processMonitoringPtBR.sealed;

type Action = 'autorizar' | 'revogar';

interface DialogProps {
    caseId: number;
    revision: number;
    onClose: () => void;
}

const FORM_IDS: Record<Action, string> = {
    autorizar: 'sealed-monitoring-authorize-form',
    revogar: 'sealed-monitoring-revoke-form',
};

function endpoint(caseId: number, action: Action): string {
    return `/erp/juridico/cases/${caseId}/monitoramento-sigiloso/${action}`;
}

/** Errors other than `reason` (stale `revision`, flash-style failures) shown as one alert. */
function OtherErrors({ errors }: { errors: Record<string, string | undefined> }) {
    const messages = Object.entries(errors)
        .filter(([key, message]) => key !== 'reason' && message)
        .map(([, message]) => message);
    if (messages.length === 0) {
        return null;
    }
    return (
        <p
            role="alert"
            className="rounded-control border border-danger/40 bg-danger-subtle px-3 py-2 text-sm text-danger-emphasis"
        >
            {messages.join(' ')}
        </p>
    );
}

function Footer({ action, processing, onClose }: { action: Action; processing: boolean; onClose: () => void }) {
    return (
        <>
            <Button variant="secondary" onClick={onClose}>
                {t.cancel}
            </Button>
            <Button
                type="submit"
                form={FORM_IDS[action]}
                variant={action === 'revogar' ? 'danger' : 'primary'}
                disabled={processing}
            >
                {action === 'revogar' ? t.confirmRevoke : t.confirmAuthorize}
            </Button>
        </>
    );
}

function useSealedForm(action: Action, { caseId, revision, onClose }: DialogProps) {
    const form = useForm({ reason: '', revision });
    if (action === 'revogar') {
        form.transform((data) => ({
            reason: data.reason.trim() || null,
            revision: data.revision,
        }));
    }
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(endpoint(caseId, action), {
            preserveScroll: true,
            onSuccess: onClose,
        });
    };
    return { form, submit };
}

/** Administrator opt-in for external monitoring of a sealed case (#204, Art. 189 CPC). */
export function AuthorizeDialog(props: DialogProps) {
    const { form, submit } = useSealedForm('autorizar', props);
    return (
        <Dialog
            open
            title={t.authorizeTitle}
            onClose={props.onClose}
            closeOnBackdrop={false}
            footer={<Footer action="autorizar" processing={form.processing} onClose={props.onClose} />}
        >
            <form id={FORM_IDS.autorizar} onSubmit={submit} noValidate className="flex flex-col gap-4">
                <p className="text-sm text-foreground">{t.authorizeIntro}</p>
                <OtherErrors errors={form.errors} />
                <FormField
                    id="sealed-monitoring-reason"
                    label={`${t.reason}*`}
                    error={form.errors.reason}
                    hint={t.reasonHint}
                >
                    <Textarea
                        name="reason"
                        rows={3}
                        value={form.data.reason}
                        onChange={(event) => form.setData('reason', event.target.value)}
                        required
                        minLength={5}
                        maxLength={500}
                        data-autofocus
                    />
                </FormField>
            </form>
        </Dialog>
    );
}

/** Revokes the opt-in; the backend deactivates any active monitor in the same transaction. */
export function RevokeDialog(props: DialogProps) {
    const { form, submit } = useSealedForm('revogar', props);
    return (
        <Dialog
            open
            title={t.revokeTitle}
            onClose={props.onClose}
            closeOnBackdrop={false}
            footer={<Footer action="revogar" processing={form.processing} onClose={props.onClose} />}
        >
            <form id={FORM_IDS.revogar} onSubmit={submit} noValidate className="flex flex-col gap-4">
                <p className="text-sm text-warning-emphasis">{t.revokeIntro}</p>
                <OtherErrors errors={form.errors} />
                <FormField
                    id="sealed-monitoring-revoke-reason"
                    label={t.revokeReason}
                    error={form.errors.reason}
                    hint={t.revokeReasonHint}
                >
                    <Textarea
                        name="reason"
                        rows={3}
                        value={form.data.reason}
                        onChange={(event) => form.setData('reason', event.target.value)}
                        maxLength={500}
                    />
                </FormField>
            </form>
        </Dialog>
    );
}
