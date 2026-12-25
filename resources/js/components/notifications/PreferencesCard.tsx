import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Button, Card, CardContent, CardDescription, CardHeader, CardTitle, FormField, Input } from '../ui';
import { PREFERENCES_URL } from '../../i18n/notifications';
import type { DeliveryMode, EventToggle, LeadField, NotificationPreferences } from './types';

type PreferencesForm = Omit<NotificationPreferences, LeadField> & Record<LeadField, string>;
type Form = InertiaFormProps<PreferencesForm>;

const DELIVERY_OPTIONS: { value: DeliveryMode; label: string; hint: string }[] = [
    { value: 'in_app_only', label: 'Somente no aplicativo', hint: 'Avisos aparecem apenas no sino e nesta página.' },
    { value: 'email', label: 'E-mail imediato', hint: 'Cada aviso também é enviado por e-mail na hora.' },
    { value: 'daily_digest', label: 'Resumo diário por e-mail', hint: 'Um único e-mail por dia com os avisos.' },
];

const LEAD_FIELDS: { name: LeadField; label: string; hint: string; max: number }[] = [
    {
        name: 'deadline_soft_lead_days',
        label: 'Antecedência do prazo interno (dias)',
        hint: 'Entre 1 e 30 dias.',
        max: 30,
    },
    {
        name: 'deadline_fatal_lead_days',
        label: 'Antecedência do prazo fatal (dias)',
        hint: 'Entre 1 e 30 dias.',
        max: 30,
    },
    {
        name: 'hearing_lead_hours',
        label: 'Antecedência de audiências e perícias (horas)',
        hint: 'Entre 1 e 168 horas.',
        max: 168,
    },
];

const EVENT_TOGGLES: { name: EventToggle; label: string }[] = [
    { name: 'notify_publication_reviews', label: 'Revisões de publicação' },
    { name: 'notify_stagnation_alerts', label: 'Alertas de processos parados' },
    { name: 'notify_deadline_workflow', label: 'Fluxo de prazos (atribuição, dupla checagem e devolução)' },
    { name: 'notify_deadline_reminders', label: 'Lembretes de prazo interno e fatal' },
    { name: 'notify_calendar_proposals', label: 'Propostas do calendário forense' },
    { name: 'notify_hearings', label: 'Lembretes de audiências e perícias' },
    { name: 'notify_client_activity', label: 'Documentos e pedidos de clientes no portal e contatos do site' },
];

const choiceRow = 'flex min-h-6 cursor-pointer items-start gap-3 rounded-control px-2 py-1.5 hover:bg-surface-subtle';
const choiceInput = 'ax-focus-ring mt-0.5 size-5 shrink-0 accent-primary';

function toPreferencesForm(preferences: NotificationPreferences): PreferencesForm {
    return {
        ...preferences,
        deadline_soft_lead_days: String(preferences.deadline_soft_lead_days),
        deadline_fatal_lead_days: String(preferences.deadline_fatal_lead_days),
        hearing_lead_hours: String(preferences.hearing_lead_hours),
    };
}

/** The backend reads i32 lead times: send numbers, never strings. */
export function toPayload(data: PreferencesForm): NotificationPreferences {
    return {
        ...data,
        deadline_soft_lead_days: Number(data.deadline_soft_lead_days),
        deadline_fatal_lead_days: Number(data.deadline_fatal_lead_days),
        hearing_lead_hours: Number(data.hearing_lead_hours),
    };
}

function FieldError({ id, message }: { id: string; message?: string }) {
    if (!message) return null;
    return (
        <p id={id} className="text-sm font-medium text-danger">
            {message}
        </p>
    );
}

function DeliveryModeField({ form }: { form: Form }) {
    const error = form.errors.delivery_mode;
    return (
        <fieldset className="flex flex-col gap-1" aria-describedby={error ? 'pref-delivery-error' : undefined}>
            <legend className="mb-1 text-sm font-semibold text-foreground">Como receber</legend>
            {DELIVERY_OPTIONS.map((option) => (
                <label key={option.value} className={choiceRow}>
                    <input
                        type="radio"
                        name="delivery_mode"
                        value={option.value}
                        checked={form.data.delivery_mode === option.value}
                        onChange={() => form.setData('delivery_mode', option.value)}
                        className={choiceInput}
                    />
                    <span className="flex flex-col">
                        <span className="text-sm font-medium text-foreground">{option.label}</span>
                        <span className="text-sm text-foreground-muted">{option.hint}</span>
                    </span>
                </label>
            ))}
            <FieldError id="pref-delivery-error" message={error} />
        </fieldset>
    );
}

function LeadTimeFields({ form }: { form: Form }) {
    return (
        <div className="grid gap-4 sm:grid-cols-3">
            {LEAD_FIELDS.map((field) => (
                <FormField
                    key={field.name}
                    label={field.label}
                    hint={field.hint}
                    error={form.errors[field.name]}
                    required
                >
                    <Input
                        type="number"
                        inputMode="numeric"
                        name={field.name}
                        min={1}
                        max={field.max}
                        step={1}
                        value={form.data[field.name]}
                        onChange={(event) => form.setData(field.name, event.target.value)}
                        className="tabular-nums"
                    />
                </FormField>
            ))}
        </div>
    );
}

function EventToggles({ form }: { form: Form }) {
    return (
        <fieldset className="flex flex-col gap-1">
            <legend className="mb-1 text-sm font-semibold text-foreground">Eventos que geram aviso</legend>
            {EVENT_TOGGLES.map((toggle) => (
                <label key={toggle.name} className={choiceRow}>
                    <input
                        type="checkbox"
                        name={toggle.name}
                        checked={form.data[toggle.name]}
                        onChange={(event) => form.setData(toggle.name, event.target.checked)}
                        className={choiceInput}
                    />
                    <span className="text-sm text-foreground">{toggle.label}</span>
                </label>
            ))}
        </fieldset>
    );
}

/** Per-user delivery preferences (#101), saved with PUT /erp/notificacoes/preferencias. */
export function PreferencesCard({ preferences }: { preferences: NotificationPreferences }) {
    const form = useForm<PreferencesForm>(toPreferencesForm(preferences));
    const submit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        form.transform(toPayload);
        form.put(PREFERENCES_URL, { preserveScroll: true });
    };
    return (
        <Card as="section" aria-labelledby="pref-title">
            <CardHeader>
                <CardTitle as="h2" id="pref-title">
                    Preferências de notificação
                </CardTitle>
                <CardDescription>Escolha como e quando o ActaZ deve avisar você.</CardDescription>
            </CardHeader>
            <CardContent>
                <form onSubmit={submit} className="flex flex-col gap-6" data-form="preferences">
                    <DeliveryModeField form={form} />
                    <LeadTimeFields form={form} />
                    <EventToggles form={form} />
                    <div>
                        <Button type="submit" loading={form.processing} loadingLabel="Salvando">
                            Salvar preferências
                        </Button>
                    </div>
                </form>
            </CardContent>
        </Card>
    );
}
