import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import {
    assistedReasonDescription,
    botChannelLabel,
    credentialsText,
    formatDay,
    kindBadge,
    kindName,
} from '../../../i18n/filingCredentials';
import { FILING_BASE } from '../../../i18n/filingPackages';
import { Badge, Button, FormField, Select, Textarea } from '../../ui';
import { choiceClass, InlineError, Notice, SectionCard } from '../../deadlines/surface';
import type { ActorCredentialOption, BotFilingView, PackageDetail } from './types';
import { canFile, canRecordManualReceipt, type FilingAccess, isConfirmer, readyForReceipt } from './workflow';

const t = credentialsText.bot;

/** Returns only channels the server marked as actually runnable (never `pje_browser`). */
export function runnableChannels(bot: BotFilingView): string[] {
    return (bot.available_channels ?? []).filter((channel) => channel === 'pje_mni');
}

function useBotForm(pkg: PackageDetail, bot: BotFilingView, channels: string[]) {
    const preferred = bot.preferred_channel && channels.includes(bot.preferred_channel) ? bot.preferred_channel : null;
    const form = useForm({
        channel: preferred ?? channels[0] ?? '',
        credential_id: String(bot.actor_credentials[0]?.id ?? ''),
    });
    form.transform((data) => ({
        channel: data.channel,
        credential_id: data.credential_id ? Number(data.credential_id) : null,
        revision: pkg.revision,
    }));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${FILING_BASE}/${pkg.id}/protocolar-bot`, { preserveScroll: true });
    };
    return { form, submit };
}

function useCourtCheckForm(pkg: PackageDetail, requiresReason: boolean) {
    const form = useForm({ confirmed_absent: false, reason: '' });
    form.transform(
        (data) =>
            (requiresReason
                ? { revision: pkg.revision, confirmed_absent: data.confirmed_absent, reason: data.reason.trim() }
                : { revision: pkg.revision, confirmed_absent: data.confirmed_absent }) as unknown as typeof data,
    );
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (!form.data.confirmed_absent) {
            form.setError('confirmed_absent', t.courtCheckRequired);
            return;
        }
        if (requiresReason && form.data.reason.trim().length < 5) {
            form.setError('reason', t.courtCheckReasonRequired);
            return;
        }
        form.post(`${FILING_BASE}/${pkg.id}/confirmar-conferencia-tribunal`, { preserveScroll: true });
    };
    return { form, submit };
}

function CourtCheckReasonField({ form }: { form: ReturnType<typeof useCourtCheckForm>['form'] }) {
    return (
        <FormField
            id="court-check-reason"
            label={t.courtCheckReasonLabel}
            hint={t.courtCheckReasonHint}
            required
            error={form.errors.reason}
        >
            <Textarea
                name="reason"
                rows={2}
                maxLength={500}
                value={form.data.reason}
                onChange={(e) => form.setData('reason', e.target.value)}
            />
        </FormField>
    );
}

function CourtCheckForm({ pkg }: { pkg: PackageDetail }) {
    const requiresReason = Boolean(pkg.protocol_number && pkg.protocol_unconfirmed);
    const { form, submit } = useCourtCheckForm(pkg, requiresReason);
    return (
        <form onSubmit={submit} noValidate className="space-y-3" data-filing="court-check-form">
            <div>
                <div className="flex items-start gap-2">
                    <input
                        id="court-check-absent"
                        name="confirmed_absent"
                        type="checkbox"
                        checked={form.data.confirmed_absent}
                        onChange={(e) => form.setData('confirmed_absent', e.target.checked)}
                        className={`${choiceClass} mt-0.5`}
                    />
                    <label htmlFor="court-check-absent" className="text-sm text-foreground">
                        {t.courtCheckLabel}
                    </label>
                </div>
                <InlineError id="court-check-absent-error" error={form.errors.confirmed_absent} role="alert" />
            </div>
            {requiresReason && <CourtCheckReasonField form={form} />}
            <Button type="submit" variant="secondary" disabled={form.processing}>
                {t.courtCheckSubmit}
            </Button>
        </form>
    );
}

function credentialOption(c: ActorCredentialOption) {
    return { value: String(c.id), label: `${c.label} — ${kindName(c.kind)} (${kindBadge(c.kind).label})` };
}

function BotForm({ pkg, bot, channels }: { pkg: PackageDetail; bot: BotFilingView; channels: string[] }) {
    const { form, submit } = useBotForm(pkg, bot, channels);
    return (
        <form onSubmit={submit} noValidate className="space-y-4" data-filing="bot-form">
            <FormField id="bot-channel" label={t.channel} required error={form.errors.channel}>
                <Select
                    name="channel"
                    value={form.data.channel}
                    options={channels.map((value) => ({ value, label: botChannelLabel(value) }))}
                    onChange={(e) => form.setData('channel', e.target.value)}
                />
            </FormField>
            <FormField id="bot-credential" label={t.credential} required error={form.errors.credential_id}>
                <Select
                    name="credential_id"
                    value={form.data.credential_id}
                    options={bot.actor_credentials.map(credentialOption)}
                    onChange={(e) => form.setData('credential_id', e.target.value)}
                />
            </FormField>
            <Button type="submit" disabled={form.processing}>
                {t.submit}
            </Button>
        </form>
    );
}

function ChannelList({ channels }: { channels: string[] }) {
    return (
        <div className="flex flex-wrap items-center gap-2" data-filing="bot-channels">
            <span className="text-sm font-medium text-foreground">{t.channels}:</span>
            {channels.map((channel) => (
                <Badge key={channel} tone="info">
                    {botChannelLabel(channel)}
                </Badge>
            ))}
        </div>
    );
}

function CredentialList({ credentials }: { credentials: ActorCredentialOption[] }) {
    return (
        <div>
            <h3 className="mb-2 text-sm font-medium text-foreground">{t.credentials}</h3>
            <ul className="space-y-2" data-filing="bot-credentials">
                {credentials.map((c) => (
                    <li key={c.id} data-credential-id={c.id} className="flex flex-wrap items-center gap-2 text-sm">
                        <span className="text-foreground">{c.label}</span>
                        <Badge tone={kindBadge(c.kind).tone}>{kindBadge(c.kind).label}</Badge>
                        <span className="text-foreground-muted">
                            {c.subject_cn} · {t.expires} {formatDay(c.expires_at)}
                        </span>
                    </li>
                ))}
            </ul>
        </div>
    );
}

type PanelProps = { pkg: PackageDetail; access: FilingAccess; bot?: BotFilingView | null };

function Gate({ pkg, access, bot, channels }: PanelProps & { bot: BotFilingView; channels: string[] }) {
    if (!readyForReceipt(pkg)) return <Notice tone="info">{t.notReady}</Notice>;
    if (!isConfirmer(pkg, access)) return <Notice tone="info">{t.notConfirmer}</Notice>;
    if (!canFile(pkg, access)) return null;
    return <BotForm pkg={pkg} bot={bot} channels={channels} />;
}

function handoffNoticeText(pkg: PackageDetail, hasReceiptForm: boolean): string {
    if (pkg.protocol_number) {
        return pkg.protocol_unconfirmed
            ? t.protocolUnconfirmedNotice(pkg.protocol_number, hasReceiptForm, pkg.secondary_protocol_number)
            : t.protocolAlreadyReturned(pkg.protocol_number, hasReceiptForm, pkg.secondary_protocol_number);
    }
    if (pkg.handoff_requires_court_check || pkg.status === 'handoff_required') {
        return hasReceiptForm ? t.handoffDescription : t.handoffDescriptionNoForm;
    }
    if (pkg.case_unresolved_handoff) return t.caseUnresolvedHandoff;
    return hasReceiptForm ? t.handoffDescription : t.handoffDescriptionNoForm;
}

function CourtCheckGateCard({ pkg, access }: { pkg: PackageDetail; access: FilingAccess }) {
    const canClearAbsent =
        Boolean(pkg.handoff_requires_court_check) &&
        (!pkg.protocol_number || Boolean(pkg.protocol_unconfirmed)) &&
        access.canManage;
    const hasReceiptForm = canRecordManualReceipt(pkg, access);
    return (
        <SectionCard id="filing-bot" title={t.handoffTitle} className="space-y-4">
            <Notice tone="warning" data-filing="bot-handoff">
                {handoffNoticeText(pkg, hasReceiptForm)}
            </Notice>
            {canClearAbsent && <CourtCheckForm pkg={pkg} />}
        </SectionCard>
    );
}

function hasPendingCourtCheck(pkg: PackageDetail): boolean {
    return (
        pkg.status === 'handoff_required' ||
        Boolean(pkg.handoff_requires_court_check) ||
        Boolean(pkg.case_unresolved_handoff)
    );
}

/** Offers automatic filing only for channels that can really run; blocks re-filing cues whenever court check is pending. */
export default function BotFilingPanel({ pkg, access, bot }: PanelProps) {
    if (!bot || pkg.status === 'filed') return null;
    if (pkg.status === 'cancelled') {
        return pkg.handoff_requires_court_check ? <CourtCheckGateCard pkg={pkg} access={access} /> : null;
    }
    if (pkg.status === 'submitting') {
        return (
            <SectionCard id="filing-bot" title={t.submittingTitle}>
                <Notice tone="warning" data-filing="bot-submitting">
                    {t.submittingDescription}
                </Notice>
            </SectionCard>
        );
    }
    if (hasPendingCourtCheck(pkg)) return <CourtCheckGateCard pkg={pkg} access={access} />;
    const channels = runnableChannels(bot);
    if (channels.length === 0 || bot.actor_credentials.length === 0) {
        const hasReceiptForm = canRecordManualReceipt(pkg, access);
        return (
            <SectionCard id="filing-bot" title={t.assistedTitle}>
                <Notice tone="info" data-filing="bot-disabled">
                    {assistedReasonDescription(bot.unavailable_reason, hasReceiptForm)}
                </Notice>
            </SectionCard>
        );
    }
    return (
        <SectionCard id="filing-bot" title={t.title} description={t.description} className="space-y-4">
            <Notice tone="warning" data-filing="bot-guardrail">
                {t.guardrail}
            </Notice>
            <ChannelList channels={channels} />
            <CredentialList credentials={bot.actor_credentials} />
            <Gate pkg={pkg} access={access} bot={bot} channels={channels} />
        </SectionCard>
    );
}
