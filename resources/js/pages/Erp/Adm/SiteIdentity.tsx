import { Form, Head, usePage } from '@inertiajs/react';
import type { ComponentProps, ReactNode } from 'react';
import { siteIdentityText as text } from '../../../i18n/siteIdentity';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm_id: number;
    firm_name: string;
    identity: {
        responsible_name: string | null;
        registrations: { state: string; number: string }[];
        revocation_email: string | null;
        revocation_phone: string | null;
        website_assistant_enabled: boolean;
        transfer_basis_confirmed_on: string | null;
    };
}

const fieldClass =
    'w-full rounded-md border border-slate-500 bg-white px-3 py-2 text-base focus-visible:outline-2 focus-visible:outline-indigo-700 aria-invalid:border-red-700';

export default function SiteIdentity({ firm_id, firm_name, identity }: Props) {
    const { status, siteIdentity } = usePage<{
        status?: string | null;
        siteIdentity: { missing: string[] };
    }>().props;
    const registrations = identity.registrations.map(({ state, number }) => `${state} ${number}`).join('\n');

    return (
        <ErpLayout firmName={firm_name} title={text.settings}>
            <Head title={text.settings} />
            <div className="mb-4 max-w-2xl space-y-3 text-sm text-slate-700">
                <p>{text.publicationHelp}</p>
                {siteIdentity.missing.length === 0 && <p>{text.publicationReady}</p>}
                <div role="status">{status && <p className="text-emerald-800">{status}</p>}</div>
            </div>
            <Form
                action={`/adm/site-identity/${firm_id}`}
                method="patch"
                className="flex max-w-2xl flex-col gap-5 rounded-lg border border-slate-200 bg-white p-5"
                options={{ preserveScroll: true }}
            >
                {({ errors, processing }) => (
                    <>
                        <IdentityField
                            name="responsible_name"
                            label={text.missing.responsible_name}
                            error={errors.responsible_name}
                            defaultValue={identity.responsible_name ?? ''}
                            maxLength={160}
                        />
                        <div className="space-y-1">
                            <label className="block font-medium" htmlFor="registrations">
                                {text.registrationsLabel}
                            </label>
                            <p id="registrations-help" className="text-sm text-slate-700">
                                {text.registrationsHelp}
                            </p>
                            <textarea
                                id="registrations"
                                name="registrations"
                                className={fieldClass}
                                rows={3}
                                maxLength={300}
                                defaultValue={registrations}
                                aria-invalid={errors.registrations ? true : undefined}
                                aria-describedby={
                                    errors.registrations
                                        ? 'registrations-help registrations-error'
                                        : 'registrations-help'
                                }
                            />
                            <FieldError name="registrations">{errors.registrations}</FieldError>
                        </div>
                        <fieldset className="space-y-3">
                            <legend className="font-medium">{text.revocationTitle}</legend>
                            <p className="text-sm text-slate-700">{text.revocationHelp}</p>
                            <IdentityField
                                name="revocation_email"
                                label={text.email}
                                type="email"
                                error={errors.revocation_email}
                                defaultValue={identity.revocation_email ?? ''}
                                maxLength={254}
                            />
                            <IdentityField
                                name="revocation_phone"
                                label={text.phone}
                                type="tel"
                                error={errors.revocation_phone}
                                defaultValue={identity.revocation_phone ?? ''}
                                maxLength={30}
                            />
                        </fieldset>
                        <fieldset className="space-y-3 rounded-md border border-slate-300 p-4">
                            <legend className="px-1 font-medium">{text.assistantSettings.title}</legend>
                            <p className="text-sm text-slate-700">{text.assistantSettings.gates}</p>
                            <p className="text-sm text-slate-700">{text.assistantSettings.details}</p>
                            <p className="text-sm text-slate-700">
                                {text.assistantSettings.sources}{' '}
                                <a className="underline" href="https://business.safety.google/processorterms/">
                                    DPA do Google
                                </a>
                                {' · '}
                                <a
                                    className="underline"
                                    href="https://www.gov.br/anpd/pt-br/acesso-a-informacao/institucional/atos-normativos/regulamentacoes_anpd/resolucao-cd-anpd-no-19-de-23-de-agosto-de-2024"
                                >
                                    Resolução CD/ANPD nº 19/2024
                                </a>
                            </p>
                            <label className="flex items-start gap-3">
                                <input
                                    type="checkbox"
                                    name="website_assistant_enabled"
                                    value="1"
                                    defaultChecked={identity.website_assistant_enabled}
                                    className="mt-1 size-4 accent-indigo-700"
                                />
                                <span className="font-medium">{text.assistantSettings.enable}</span>
                            </label>
                            <p className="text-sm text-slate-700">
                                {identity.transfer_basis_confirmed_on
                                    ? `${text.assistantSettings.confirmed} ${identity.transfer_basis_confirmed_on}.`
                                    : text.assistantSettings.notConfirmed}
                            </p>
                        </fieldset>
                        <button
                            type="submit"
                            disabled={processing}
                            className="self-start rounded-md bg-indigo-700 px-4 py-2 font-semibold text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:opacity-60"
                        >
                            {processing ? text.saving : text.save}
                        </button>
                    </>
                )}
            </Form>
        </ErpLayout>
    );
}

function IdentityField({
    name,
    label,
    error,
    ...input
}: ComponentProps<'input'> & { name: string; label: string; error?: string }) {
    return (
        <div className="space-y-1">
            <label className="block font-medium" htmlFor={name}>
                {label}
            </label>
            <input
                {...input}
                id={name}
                name={name}
                className={fieldClass}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? `${name}-error` : undefined}
            />
            <FieldError name={name}>{error}</FieldError>
        </div>
    );
}

function FieldError({ name, children }: { name: string; children: ReactNode }) {
    return (
        <div id={`${name}-error`} role="alert" className="text-sm text-red-700">
            {children}
        </div>
    );
}
