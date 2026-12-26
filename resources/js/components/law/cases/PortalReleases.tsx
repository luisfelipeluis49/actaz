import { router, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { Button, FormField, Input, Notice, Select } from '@/components/ui';

import { dayInSaoPaulo, formatTimestampBR } from '../../../i18n/cases';
import { portalStrings } from '../../../i18n/portal';
import DateRow from './DateRow';
import FormFromButton, { FormEnd } from './FormFromButton';
import PortalGroup from './PortalGroup';

const t = portalStrings.erp.releases;

type ReleasedDocument = {
    id: number;
    name: string;
    released_at: string;
    released_by: string | null;
    first_downloaded_at: string | null;
    has_newer_version: boolean;
};

export type CaseReleases = {
    released: ReleasedDocument[];
    /** Without this right `options` is empty, whatever the case has. */
    can_see_vault: boolean;
    /** Documents of this case that may still go to the client. */
    options: { id: number; title: string; title_unreadable: boolean; version_number: number }[];
};

type Props = CaseReleases & { caseId: number; portalEnabled: boolean };

type FormProps = Pick<Props, 'caseId' | 'options'> & { onDone: () => void };

function useRelease({ caseId, options, onDone }: FormProps) {
    const form = useForm({ vault_document_id: '', name: '' });
    // The version of the moment of the choice: the page may learn of a newer one while the form is open.
    const [seenVersion, setSeenVersion] = useState<number | null>(null);
    const optionOf = (id: string) => options.find((option) => String(option.id) === id);
    const choose = (id: string) => {
        const option = optionOf(id);
        form.setData({ vault_document_id: id, name: option && !option.title_unreadable ? option.title : '' });
        setSeenVersion(option?.version_number ?? null);
    };
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((chosen) => ({
            ...chosen,
            version_number: seenVersion ?? optionOf(chosen.vault_document_id)?.version_number,
        }));
        form.post(`/erp/juridico/cases/${caseId}/portal/documentos`, {
            preserveScroll: true,
            onSuccess: onDone,
            // The refusal says that there is a newer version, so the next click is about that one.
            onError: (refused) => refused.vault_document_id && setSeenVersion(null),
        });
    };
    return { form, choose, submit };
}

function ReleaseForm(props: FormProps) {
    const { form, choose, submit } = useRelease(props);
    const { options, onDone } = props;
    const { data, errors, processing } = form;
    return (
        <form onSubmit={submit} className="space-y-4">
            <FormField label={t.document} hint={t.documentHint} error={errors.vault_document_id}>
                <Select
                    required
                    placeholder={t.choose}
                    options={options.map(({ id, title }) => ({ value: String(id), label: title }))}
                    value={data.vault_document_id}
                    onChange={(event) => choose(event.target.value)}
                />
            </FormField>
            <FormField label={t.name} hint={t.nameHint} error={errors.name}>
                <Input
                    required
                    maxLength={200}
                    value={data.name}
                    onChange={(event) => form.setData('name', event.target.value)}
                />
            </FormField>
            <FormEnd onCancel={onDone}>
                <Button type="submit" size="sm" loading={processing} loadingLabel={t.releasing}>
                    {t.release}
                </Button>
            </FormEnd>
        </form>
    );
}

function ReleaseRow({ caseId, release }: { caseId: number; release: ReleasedDocument }) {
    const [sending, setSending] = useState(false);
    const withdraw = () =>
        router.delete(`/erp/juridico/cases/${caseId}/portal/documentos/${release.id}`, {
            preserveScroll: true,
            onStart: () => setSending(true),
            onFinish: () => setSending(false),
        });
    const downloaded = release.first_downloaded_at;
    return (
        <DateRow
            date={dayInSaoPaulo(new Date(release.released_at))}
            title={release.name}
            detail={
                <>
                    <p className="tabular-nums">
                        {t.releasedAt(formatTimestampBR(release.released_at), release.released_by)}
                    </p>
                    <p className="tabular-nums">
                        {downloaded ? t.downloadedAt(formatTimestampBR(downloaded)) : t.notDownloaded}
                    </p>
                    {release.has_newer_version && <p className="mt-1 text-foreground">{t.newerVersion}</p>}
                </>
            }
            end={
                <Button
                    variant="secondary"
                    size="sm"
                    aria-label={t.withdrawLabel(release.name)}
                    onClick={withdraw}
                    loading={sending}
                    loadingLabel={t.withdrawing}
                >
                    {t.withdraw}
                </Button>
            }
        />
    );
}

function whyNoOption(canSeeVault: boolean, released: number) {
    if (!canSeeVault) return t.noVaultAccess;
    return released === 0 ? t.nothingToRelease : t.allReleased;
}

/** The documents of the firm that the client may download, and the form that releases one more. */
export default function PortalReleases({ caseId, portalEnabled, released, can_see_vault, options }: Props) {
    const state = released.length === 0 ? t.none : t.count(released.length);
    return (
        <div className="space-y-3">
            {released.length > 0 && (
                <PortalGroup title={t.title} shown={state}>
                    {released.map((release) => (
                        <ReleaseRow key={release.id} caseId={caseId} release={release} />
                    ))}
                </PortalGroup>
            )}
            {released.length > 0 && !portalEnabled && <Notice tone="warning">{t.portalOff}</Notice>}
            {options.length === 0 ? (
                <p className="text-sm text-foreground-muted">{whyNoOption(can_see_vault, released.length)}</p>
            ) : (
                <FormFromButton
                    button={t.release}
                    form={(close) => <ReleaseForm caseId={caseId} options={options} onDone={close} />}
                >
                    {released.length === 0 ? t.intro : null}
                </FormFromButton>
            )}
        </div>
    );
}
