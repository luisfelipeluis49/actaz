import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { useState } from 'react';

import { collectionText } from '../../../../i18n/finance-collection';
import { Lively } from '../../../motion';
import { Button, FormField, Input, Notice, Select } from '../../../ui';
import { CloseIcon } from '../../../ui/icons';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { staying } from '../forms/staying';
import type { FinanceTitle, Reminder } from '../titles-types';
import { dayLabel, MAX_DISTANCE, MAX_REMINDERS, USUAL_DAYS, withDay, zonesWith } from './reminder-days';
import { ReminderStatusList } from './ReminderStatusList';

type RemindersData = { offsets: number[]; channels: string[]; timezone: string };
type RemindersForm = InertiaFormProps<RemindersData>;

const CHANNELS = [
    { value: 'email', label: 'E-mail' },
    { value: 'whatsapp', label: 'WhatsApp' },
];

function usualChannels(title: FinanceTitle): string[] {
    return !title.contact_email_available && title.contact_phone_available ? ['whatsapp'] : ['email'];
}

function useReminders(title: FinanceTitle, saved: Reminder[], onSaved: () => void) {
    const active = saved.filter((reminder) => reminder.active);
    const days = active.reduce<number[]>((all, { offset_days: day }) => withDay(all, day), []);
    const form = useForm<RemindersData>({
        offsets: days.length ? days : USUAL_DAYS,
        channels: active.length ? [...new Set(active.map(({ channel }) => channel))] : usualChannels(title),
        timezone: active[0]?.timezone ?? saved[0]?.timezone ?? 'America/Sao_Paulo',
    });
    const submit = () => {
        /* Without days there is nothing to send, and the server clears the reminders. */
        form.transform((data) => ({ ...data, channels: data.offsets.length ? data.channels : [] }));
        form.post(`/erp/financeiro/titulos/${title.id}/lembretes`, staying(onSaved));
    };
    return { form, submit };
}

function DayChips({ days, onRemove }: { days: number[]; onRemove: (day: number) => void }) {
    if (days.length === 0) return <p className="text-sm text-foreground-muted">Nenhum lembrete.</p>;
    return (
        <Lively className="relative flex flex-wrap gap-2">
            {days.map((day) => (
                <li
                    key={day}
                    className="inline-flex h-8 items-center gap-1 rounded-pill bg-neutral-subtle pr-1 pl-3 text-sm text-neutral-emphasis"
                >
                    {dayLabel(day)}
                    <button
                        type="button"
                        aria-label={`Remover lembrete ${dayLabel(day)}`}
                        onClick={() => onRemove(day)}
                        className="ax-focus-ring grid size-6 cursor-pointer place-items-center rounded-pill hover:bg-foreground/7"
                    >
                        <CloseIcon className="size-3.5" />
                    </button>
                </li>
            ))}
        </Lively>
    );
}

/** One more day: a number, and before or after the due date. */
function AddDay({ days, onAdd }: { days: number[]; onAdd: (day: number) => void }) {
    const [text, setText] = useState('');
    const [side, setSide] = useState('1');
    const day = Number(text) * Number(side);
    const full = days.length >= MAX_REMINDERS;
    const usable = /^\d+$/.test(text) && Math.abs(day) <= MAX_DISTANCE && !days.includes(day);
    const add = () => {
        onAdd(day);
        setText('');
    };
    if (full) return <p className="text-xs text-foreground-muted">Até {MAX_REMINDERS} lembretes por título.</p>;
    return (
        <div className="grid grid-cols-[5rem_1fr_auto] items-center gap-2">
            <Input
                type="number"
                min="0"
                max={MAX_DISTANCE}
                aria-label="Dias"
                placeholder="Dias"
                value={text}
                onChange={(event) => setText(event.target.value)}
            />
            <Select
                aria-label="Antes ou depois"
                value={side}
                onChange={(event) => setSide(event.target.value)}
                options={[
                    { value: '-1', label: 'antes do vencimento' },
                    { value: '1', label: 'depois do vencimento' },
                ]}
            />
            <Button variant="secondary" disabled={!usable} onClick={add}>
                Adicionar
            </Button>
        </div>
    );
}

function Channels({ form }: { form: RemindersForm }) {
    const { channels } = form.data;
    const toggle = (value: string, on: boolean) =>
        form.setData('channels', on ? [...channels, value] : channels.filter((channel) => channel !== value));
    return (
        <fieldset>
            <legend className="mb-2 text-sm font-medium text-foreground">Enviar por</legend>
            <div className="flex gap-5">
                {CHANNELS.map(({ value, label }) => (
                    <label key={value} className="inline-flex items-center gap-2 text-sm text-foreground">
                        <input
                            type="checkbox"
                            checked={channels.includes(value)}
                            onChange={(event) => toggle(value, event.target.checked)}
                        />
                        {label}
                    </label>
                ))}
            </div>
            {channels.includes('whatsapp') && (
                <p className="mt-2 text-xs text-foreground-muted">{collectionText.whatsappDueDateOnlyHint}</p>
            )}
        </fieldset>
    );
}

/** Reminders that would reach nobody. */
function MissingContact({ title, saved }: { title: FinanceTitle; saved: Reminder[] }) {
    const lost = saved.filter(({ status }) => status === 'sem_destinatario');
    const reachable = title.contact_email_available || title.contact_phone_available;
    if (reachable && lost.length === 0) return null;
    const label = (channel: string) => CHANNELS.find(({ value }) => value === channel)?.label ?? channel;
    const lostText = lost.map(({ offset_days: day, channel }) => `${dayLabel(day)} (${label(channel)})`).join(', ');
    return (
        <p role="status" className={`${WIDE} text-xs text-warning-emphasis`}>
            {!reachable && 'O contato não tem e-mail nem telefone: o lembrete fica sem destinatário. '}
            {lost.length > 0 && `Sem destinatário: ${lostText}.`}
        </p>
    );
}

function Days({ form }: { form: RemindersForm }) {
    const { offsets } = form.data;
    const refused = form.errors.offsets ?? form.errors.channels;
    const keep = (days: number[]) => form.setData('offsets', days);
    return (
        <div className={`${WIDE} space-y-3`}>
            <p className="text-sm font-medium text-foreground">Dias em relação ao vencimento</p>
            <DayChips days={offsets} onRemove={(day) => keep(offsets.filter((other) => other !== day))} />
            <AddDay days={offsets} onAdd={(day) => keep(withDay(offsets, day))} />
            {refused && (
                <p role="alert" className="text-sm font-medium text-danger">
                    {refused}
                </p>
            )}
        </div>
    );
}

type RemindersProps = {
    title: FinanceTitle;
    reminders: Reminder[];
    autoSendEnabled: boolean;
    onClose: () => void;
};

/** When and how the client is reminded of a receivable. */
export function RemindersDialog({ title, reminders, autoSendEnabled, onClose }: RemindersProps) {
    const saved = reminders.filter(({ title_id: id }) => id === title.id);
    const { form, submit } = useReminders(title, saved, onClose);
    const { timezone } = form.data;
    return (
        <FormDialog
            title="Lembretes"
            description={[title.description, title.contact_name].filter(Boolean).join(' · ')}
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Salvar lembretes"
        >
            {!autoSendEnabled && (
                <div className={WIDE}>
                    <Notice tone="warning" title={collectionText.autoSendOffTitle}>
                        <p className="mt-0.5 text-xs">{collectionText.autoSendOffDescription}</p>
                    </Notice>
                </div>
            )}
            <Days form={form} />
            <Channels form={form} />
            <FormField label="Horário do cliente" hint="Sai às 9h, em dia útil." error={form.errors.timezone}>
                <Select
                    value={timezone}
                    onChange={(event) => form.setData('timezone', event.target.value)}
                    options={zonesWith(timezone)}
                />
            </FormField>
            <MissingContact title={title} saved={saved} />
            {saved.length > 0 && (
                <div className={`${WIDE} border-t border-border pt-3`}>
                    <ReminderStatusList reminders={saved} />
                </div>
            )}
        </FormDialog>
    );
}
