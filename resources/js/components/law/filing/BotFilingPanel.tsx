import { Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import {
    botChannelLabel,
    CREDENTIALS_BASE,
    credentialsText,
    formatDay,
    kindBadge,
    kindName,
} from '../../../i18n/filingCredentials';
import { FILING_BASE } from '../../../i18n/filingPackages';
import { Badge, Button, FormField, Select } from '../../ui';
import { linkClass, Notice, SectionCard } from '../../deadlines/surface';
import type { ActorCredentialOption, BotFilingView, PackageDetail } from './types';
import { canFile, type FilingAccess, isConfirmer, isTerminal, readyForReceipt } from './workflow';

const t = credentialsText.bot;

export function enabledChannels(bot: BotFilingView): string[] {
    const channels: string[] = [];
    if (bot.pje_mni_enabled) channels.push('pje_mni');
    if (bot.pje_rpa_enabled) channels.push('pje_browser');
    return channels;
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
    if (channels.length === 0) {
        return (
            <Notice tone="info" data-filing="bot-disabled">
                {t.channelsDisabled}
            </Notice>
        );
    }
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
    if (credentials.length === 0) {
        return (
            <Notice tone="warning" data-filing="bot-no-credentials">
                {t.noCredentials}{' '}
                <Link href={CREDENTIALS_BASE} className={linkClass}>
                    {t.noCredentialsLink}
                </Link>
                .
            </Notice>
        );
    }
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
    if (channels.length === 0 || bot.actor_credentials.length === 0) return null;
    if (!readyForReceipt(pkg)) return <Notice tone="info">{t.notReady}</Notice>;
    if (!isConfirmer(pkg, access)) return <Notice tone="info">{t.notConfirmer}</Notice>;
    if (!canFile(pkg, access)) return null;
    return <BotForm pkg={pkg} bot={bot} channels={channels} />;
}

/** Automated PJe filing (MNI or controlled browser) with the lawyer's own certificate; never bypasses CAPTCHAs. */
export default function BotFilingPanel({ pkg, access, bot }: PanelProps) {
    if (!bot || isTerminal(pkg.status)) return null;
    const channels = enabledChannels(bot);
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
