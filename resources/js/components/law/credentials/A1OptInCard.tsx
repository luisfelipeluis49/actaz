import { useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { CREDENTIALS_BASE, credentialsText } from '../../../i18n/filingCredentials';
import { formatDateTime } from '../../../i18n/filingPackages';
import { Badge, Button, Dialog } from '../../ui';
import { Notice, SectionCard } from '../../deadlines/surface';
import { ConsentCheckbox } from './fields';
import type { FirmCustodyState } from './types';

const t = credentialsText.optIn;

function useOptInForm(enable: boolean, onDone: () => void) {
    const form = useForm({ acknowledged: false });
    form.transform((data) => ({ enabled: enable, acknowledged: enable ? data.acknowledged : false }));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (enable && !form.data.acknowledged) {
            form.setError('acknowledged', t.acknowledgeRequired);
            return;
        }
        form.post(`${CREDENTIALS_BASE}/a1-opt-in`, { preserveScroll: true, onSuccess: onDone });
    };
    return { form, submit };
}

type FooterProps = { enable: boolean; processing: boolean; onClose: () => void };

function OptInFooter({ enable, processing, onClose }: FooterProps) {
    return (
        <>
            <Button type="button" variant="secondary" onClick={onClose}>
                {t.cancel}
            </Button>
            <Button type="submit" form="a1-opt-in-form" variant={enable ? 'primary' : 'danger'} disabled={processing}>
                {enable ? t.confirmEnable : t.confirmDisable}
            </Button>
        </>
    );
}

function OptInDialog({ enable, open, onClose }: { enable: boolean; open: boolean; onClose: () => void }) {
    const { form, submit } = useOptInForm(enable, onClose);
    const footer = <OptInFooter enable={enable} processing={form.processing} onClose={onClose} />;
    return (
        <Dialog
            open={open}
            onClose={onClose}
            title={enable ? t.enableTitle : t.disableTitle}
            footer={footer}
            closeOnBackdrop={false}
        >
            <form id="a1-opt-in-form" onSubmit={submit} noValidate className="space-y-4" data-cred="opt-in-form">
                <p className="text-sm text-foreground">{enable ? t.adminDescription : t.disableDescription}</p>
                {enable && (
                    <ConsentCheckbox
                        id="a1-opt-in-acknowledged"
                        name="acknowledged"
                        checked={form.data.acknowledged}
                        onChange={(value) => form.setData('acknowledged', value)}
                        label={t.acknowledge}
                        error={form.errors.acknowledged}
                    />
                )}
            </form>
        </Dialog>
    );
}

function AdminControls({ enabled }: { enabled: boolean }) {
    const [open, setOpen] = useState(false);
    return (
        <>
            <Button type="button" variant={enabled ? 'secondary' : 'primary'} onClick={() => setOpen(true)}>
                {enabled ? t.disable : t.enable}
            </Button>
            <OptInDialog enable={!enabled} open={open} onClose={() => setOpen(false)} />
        </>
    );
}

/** Firm-level A1 custody switch: admins enable it with a liability acknowledgement; others read it. */
export default function A1OptInCard({ custody }: { custody: FirmCustodyState }) {
    return (
        <SectionCard id="cred-opt-in" title={t.title} className="space-y-4">
            <div className="flex flex-wrap items-center gap-3" data-cred="opt-in-state">
                <Badge tone={custody.enabled ? 'success' : 'neutral'}>{custody.enabled ? t.enabled : t.disabled}</Badge>
                {custody.enabled && custody.optedInAt && (
                    <span className="text-sm text-foreground-muted">
                        {t.since} {formatDateTime(custody.optedInAt)}
                    </span>
                )}
            </div>
            {custody.isAdmin ? (
                <div className="space-y-3">
                    <p className="text-sm text-foreground-muted">{t.adminDescription}</p>
                    <AdminControls enabled={custody.enabled} />
                </div>
            ) : (
                <Notice tone="info" data-cred="opt-in-readonly">
                    {t.readOnly}
                </Notice>
            )}
        </SectionCard>
    );
}
