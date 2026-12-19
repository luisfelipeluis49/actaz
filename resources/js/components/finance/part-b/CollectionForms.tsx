import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { collectionText as collection } from '../../../i18n/finance-collection';
import { Button, FormField, Input, Select } from '../../ui';
import type { ChargeConfig, FinanceTitle, Reminder } from './titles-types';

type ChargesData = {
    multa_bps: string;
    encargos_mode: string;
    contratual_monthly_bps: string;
    confirm_warning: boolean;
};
type ChargesForm = InertiaFormProps<ChargesData>;
type ReminderData = { offsets_text: string; timezone: string; channels: string[] };
type ReminderForm = InertiaFormProps<ReminderData>;

const checkbox = 'ax-focus-ring mt-0.5 size-4 accent-primary';

function useChargesForm(titleId: number, chargeConfig?: ChargeConfig) {
    const form = useForm<ChargesData>({
        multa_bps: String(chargeConfig?.multa_bps ?? 0),
        encargos_mode: chargeConfig?.encargos_mode ?? 'legal',
        contratual_monthly_bps:
            chargeConfig?.contratual_monthly_bps === null || chargeConfig?.contratual_monthly_bps === undefined
                ? ''
                : String(chargeConfig.contratual_monthly_bps),
        confirm_warning: false,
    });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.transform((data) => ({
            ...data,
            multa_bps: Number(data.multa_bps),
            contratual_monthly_bps: data.encargos_mode === 'contratual' ? Number(data.contratual_monthly_bps) : null,
        }));
        form.post(`/erp/financeiro/titulos/${titleId}/encargos`);
    }
    return { form, submit };
}

function ChargeFields({ form }: { form: ChargesForm }) {
    return (
        <>
            <FormField label={collection.multa} hint={collection.multaSuggestion}>
                <Input
                    type="number"
                    min="0"
                    max="10000"
                    step="1"
                    value={form.data.multa_bps}
                    onChange={(e) => form.setData('multa_bps', e.target.value)}
                />
            </FormField>
            <FormField label={collection.charges}>
                <Select value={form.data.encargos_mode} onChange={(e) => form.setData('encargos_mode', e.target.value)}>
                    <option value="legal">{collection.legalCharges}</option>
                    <option value="contratual">{collection.contractualCharges}</option>
                    <option value="nenhum">{collection.noCharges}</option>
                </Select>
            </FormField>
            {form.data.encargos_mode === 'contratual' && (
                <FormField label={collection.monthlyInterest}>
                    <Input
                        type="number"
                        min="0"
                        max="10000"
                        step="1"
                        required
                        value={form.data.contratual_monthly_bps}
                        onChange={(e) => form.setData('contratual_monthly_bps', e.target.value)}
                    />
                </FormField>
            )}
        </>
    );
}

export function ChargesSettingsForm({ titleId, chargeConfig }: { titleId: number; chargeConfig?: ChargeConfig }) {
    const { form, submit } = useChargesForm(titleId, chargeConfig);
    return (
        <form onSubmit={submit} aria-label={`${collection.chargeSettings} do título ${titleId}`} className="grid gap-2">
            <h3 className="text-sm font-semibold text-foreground">{collection.chargeSettings}</h3>
            <ChargeFields form={form} />
            {Number(form.data.multa_bps) > 1000 && (
                <label className="flex items-start gap-2 text-xs text-foreground">
                    <input
                        type="checkbox"
                        className={checkbox}
                        checked={form.data.confirm_warning}
                        onChange={(e) => form.setData('confirm_warning', e.target.checked)}
                    />
                    <span>{collection.warningConfirm}</span>
                </label>
            )}
            <Button type="submit" variant="secondary" disabled={form.processing}>
                {collection.saveCharges}
            </Button>
        </form>
    );
}

function defaultChannels(title: FinanceTitle, existing: string[]): string[] {
    if (existing.length) return existing;
    if (title.contact_email_available) return ['email'];
    if (title.contact_phone_available) return ['whatsapp'];
    return ['email'];
}

function useReminderForm(title: FinanceTitle, existingReminders: Reminder[]) {
    const offsets = [...new Set(existingReminders.map((reminder) => reminder.offset_days))].sort((a, b) => a - b);
    const channels = [...new Set(existingReminders.map((reminder) => reminder.channel))];
    const form = useForm<ReminderData>({
        offsets_text: offsets.length ? offsets.join(', ') : '-2, 3, 7, 15, 30',
        timezone: existingReminders[0]?.timezone ?? 'America/Sao_Paulo',
        channels: defaultChannels(title, channels),
    });
    function submit(event: FormEvent) {
        event.preventDefault();
        const parsed = form.data.offsets_text
            .split(',')
            .map((value) => value.trim())
            .filter(Boolean)
            .map(Number);
        form.transform((data) => ({ offsets: parsed, channels: data.channels, timezone: data.timezone }));
        form.post(`/erp/financeiro/titulos/${title.id}/lembretes`);
    }
    return { form, submit };
}

function ChannelBoxes({ form }: { form: ReminderForm }) {
    return (
        <>
            {(['email', 'whatsapp'] as const).map((channel) => (
                <label className="flex items-start gap-2 text-xs text-foreground" key={channel}>
                    <input
                        type="checkbox"
                        className={checkbox}
                        checked={form.data.channels.includes(channel)}
                        onChange={(e) =>
                            form.setData(
                                'channels',
                                e.target.checked
                                    ? [...new Set([...form.data.channels, channel])]
                                    : form.data.channels.filter((value) => value !== channel),
                            )
                        }
                    />
                    <span>{channel === 'email' ? collection.email : collection.whatsapp}</span>
                </label>
            ))}
        </>
    );
}

function ReminderFields({ form, titleId }: { form: ReminderForm; titleId: number }) {
    const helpId = `reminder-help-${titleId}`;
    return (
        <>
            <FormField label={collection.offsets}>
                <Input
                    value={form.data.offsets_text}
                    onChange={(e) => form.setData('offsets_text', e.target.value)}
                    aria-describedby={helpId}
                />
            </FormField>
            <FormField label={collection.timezone}>
                <Input
                    required
                    value={form.data.timezone}
                    onChange={(e) => form.setData('timezone', e.target.value)}
                    aria-describedby={helpId}
                />
            </FormField>
            <p id={helpId} className="text-xs text-foreground-muted">
                Até cinco datas, no fuso do cliente. O envio será preparado para 09:00 em dia útil nacional.
            </p>
        </>
    );
}

function ReminderWarnings({ title, existingReminders }: { title: FinanceTitle; existingReminders: Reminder[] }) {
    const missing = existingReminders.filter((reminder) => reminder.status === 'sem_destinatario');
    return (
        <>
            {!title.contact_email_available && !title.contact_phone_available && (
                <p className="text-xs text-warning-emphasis">{collection.noContactChannel}</p>
            )}
            {missing.length > 0 && (
                <p className="text-xs text-warning-emphasis" role="status">
                    {collection.noRecipient}:{' '}
                    {missing.map((reminder) => `${reminder.offset_days}d ${reminder.channel}`).join(', ')}
                </p>
            )}
        </>
    );
}

export function RemindersForm({ title, reminders }: { title: FinanceTitle; reminders: Reminder[] }) {
    const existingReminders = reminders.filter((reminder) => reminder.title_id === title.id);
    const { form, submit } = useReminderForm(title, existingReminders);
    return (
        <form
            onSubmit={submit}
            aria-label={`${collection.reminders} do título ${title.id}`}
            className="grid gap-2 border-t border-border pt-3"
        >
            <h3 className="text-sm font-semibold text-foreground">{collection.reminders}</h3>
            <ReminderFields form={form} titleId={title.id} />
            <ChannelBoxes form={form} />
            <ReminderWarnings title={title} existingReminders={existingReminders} />
            <Button type="submit" variant="secondary" disabled={form.processing}>
                {collection.saveReminders}
            </Button>
        </form>
    );
}
