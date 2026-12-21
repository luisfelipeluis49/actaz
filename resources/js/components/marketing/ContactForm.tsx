import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Button, FormField, Input, Select, Textarea } from '../ui';

/** Bump when the consent wording below changes: the backend records which text was accepted. */
export const CONTACT_CONSENT_VERSION = 'marketing-demo-2026-12';
export const CONTACT_CONSENT_TEXT =
    'Autorizo o ActaZ a usar estes dados apenas para responder a este pedido de demonstração, conforme a LGPD (Lei 13.709/2018).';
export const CONTACT_ENDPOINT = '/contato-comercial';

const TEAM_SIZES = [
    { value: '1', label: 'Somente eu' },
    { value: '2-5', label: '2 a 5 pessoas' },
    { value: '6-20', label: '6 a 20 pessoas' },
    { value: '21+', label: 'Mais de 20 pessoas' },
];

export type ContactFormData = {
    name: string;
    email: string;
    firm: string;
    phone: string;
    team_size: string;
    message: string;
    lgpd_consent: boolean;
    consent_text_version: string;
    /** Honeypot: people never see it, bots fill it. */
    website: string;
};

export const EMPTY_CONTACT: ContactFormData = {
    name: '',
    email: '',
    firm: '',
    phone: '',
    team_size: '',
    message: '',
    lgpd_consent: false,
    consent_text_version: CONTACT_CONSENT_VERSION,
    website: '',
};

type Form = ReturnType<typeof useForm<ContactFormData>>;
type Field = Exclude<keyof ContactFormData, 'lgpd_consent'>;

function TextField({
    form,
    field,
    label,
    type = 'text',
    required,
    autoComplete,
}: {
    form: Form;
    field: Field;
    label: string;
    type?: string;
    required?: boolean;
    autoComplete?: string;
}) {
    return (
        <FormField label={label} required={required} error={form.errors[field]}>
            <Input
                name={field}
                type={type}
                autoComplete={autoComplete}
                value={form.data[field]}
                onChange={(event) => form.setData(field, event.target.value)}
            />
        </FormField>
    );
}

function ConsentField({ form }: { form: Form }) {
    const error = form.errors.lgpd_consent;
    return (
        <div className="flex flex-col gap-1.5">
            <label className="flex items-start gap-3 text-sm text-foreground">
                <input
                    type="checkbox"
                    name="lgpd_consent"
                    required
                    checked={form.data.lgpd_consent}
                    aria-invalid={error ? true : undefined}
                    aria-describedby={error ? 'lgpd-consent-error' : undefined}
                    onChange={(event) => form.setData('lgpd_consent', event.target.checked)}
                    className="ax-focus-ring mt-0.5 size-5 shrink-0 accent-primary"
                />
                <span>
                    {CONTACT_CONSENT_TEXT}
                    <span aria-hidden="true" className="ml-0.5 text-danger">
                        *
                    </span>
                </span>
            </label>
            {error && (
                <p id="lgpd-consent-error" role="alert" className="text-sm font-medium text-danger">
                    {error}
                </p>
            )}
        </div>
    );
}

function Honeypot({ form }: { form: Form }) {
    return (
        <div aria-hidden="true" className="absolute -left-[9999px] h-px w-px overflow-hidden">
            <label htmlFor="contato-website">Website</label>
            <input
                id="contato-website"
                name="website"
                tabIndex={-1}
                autoComplete="off"
                value={form.data.website}
                onChange={(event) => form.setData('website', event.target.value)}
            />
        </div>
    );
}

function DetailFields({ form }: { form: Form }) {
    return (
        <>
            <FormField label="Tamanho da equipe" error={form.errors.team_size}>
                <Select
                    name="team_size"
                    placeholder="Selecione"
                    options={TEAM_SIZES}
                    value={form.data.team_size}
                    onChange={(event) => form.setData('team_size', event.target.value)}
                />
            </FormField>
            <FormField
                label="Como podemos ajudar?"
                required
                error={form.errors.message}
                hint="Não inclua dados de processos ou de clientes."
                className="sm:col-span-2"
            >
                <Textarea
                    name="message"
                    rows={5}
                    value={form.data.message}
                    onChange={(event) => form.setData('message', event.target.value)}
                />
            </FormField>
        </>
    );
}

const FIELD_KEYS = new Set(['name', 'email', 'firm', 'phone', 'team_size', 'message', 'lgpd_consent']);

/** Errors with no visible field (consent version, honeypot, throttling) must not fail silently. */
function FormLevelError({ form }: { form: Form }) {
    const messages = Object.entries(form.errors)
        .filter(([field, message]) => !FIELD_KEYS.has(field) && message)
        .map(([, message]) => message);
    if (messages.length === 0) return null;
    return (
        <p role="alert" className="text-sm font-medium text-danger sm:col-span-2">
            {messages.join(' ')}
        </p>
    );
}

/** Demo request form (M8 FormField/Input/Textarea/Button), posted with Inertia to `/contato-comercial`. */
export default function ContactForm({ labelledBy = 'form-demo' }: { labelledBy?: string }) {
    const form = useForm<ContactFormData>(EMPTY_CONTACT);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(CONTACT_ENDPOINT, { preserveScroll: true, onSuccess: () => form.reset() });
    };
    return (
        <form onSubmit={submit} aria-labelledby={labelledBy} className="relative grid gap-5 sm:grid-cols-2">
            <TextField form={form} field="name" label="Nome" required autoComplete="name" />
            <TextField
                form={form}
                field="email"
                label="E-mail profissional"
                type="email"
                required
                autoComplete="email"
            />
            <TextField form={form} field="firm" label="Escritório" autoComplete="organization" />
            <TextField form={form} field="phone" label="Telefone (opcional)" type="tel" autoComplete="tel" />
            <DetailFields form={form} />
            <Honeypot form={form} />
            <FormLevelError form={form} />
            <div className="flex flex-col gap-5 sm:col-span-2">
                <ConsentField form={form} />
                <Button
                    type="submit"
                    size="lg"
                    loading={form.processing}
                    loadingLabel="Enviando"
                    className="w-full sm:w-fit"
                >
                    Solicitar demonstração
                </Button>
            </div>
        </form>
    );
}
