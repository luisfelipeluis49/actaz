import { Form } from '@inertiajs/react';

import { formatIsoDateBR } from '../../../i18n/cases';
import { siteIdentityText as text } from '../../../i18n/siteIdentity';
import { Button, Select, Textarea } from '../../ui';
import { labelClass, mutedText } from '../AdmUi';
import { ExternalLink, FieldError, formCard, IdentityField, RevisionField, useFormRevision } from './fields';

import type { Identity } from './types';
type Errors = Record<string, string | undefined>;

const ANPD_RESOLUTION =
    'https://www.gov.br/anpd/pt-br/acesso-a-informacao/institucional/atos-normativos/regulamentacoes_anpd/resolucao-cd-anpd-no-19-de-23-de-agosto-de-2024';
const s = text.assistantSettings;

function RegistrationsField({ identity, error }: { identity: Identity; error?: string }) {
    return (
        <div className="space-y-1">
            <label className={`block ${labelClass}`} htmlFor="registrations">
                {text.registrationsLabel}
            </label>
            <p id="registrations-help" className={mutedText}>
                {text.registrationsHelp}
            </p>
            <Textarea
                id="registrations"
                name="registrations"
                rows={3}
                maxLength={300}
                defaultValue={identity.registrations.map(({ state, number }) => `${state} ${number}`).join('\n')}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? 'registrations-help registrations-error' : 'registrations-help'}
            />
            <FieldError name="registrations">{error}</FieldError>
        </div>
    );
}

function RevocationFields({ identity, errors }: { identity: Identity; errors: Errors }) {
    return (
        <fieldset className="space-y-3">
            <legend className="font-medium">{text.revocationTitle}</legend>
            <p className={mutedText}>{text.revocationHelp}</p>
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
    );
}

function MechanismField({ identity }: { identity: Identity }) {
    return (
        <div className="space-y-1">
            <label className={`block ${labelClass}`} htmlFor="transfer_mechanism">
                {s.mechanismLabel}
            </label>
            <Select
                id="transfer_mechanism"
                name="transfer_mechanism"
                defaultValue={identity.transfer_mechanism ?? 'anpd_standard_contractual_clauses'}
                aria-describedby="transfer-mechanism-help"
                options={[{ value: 'anpd_standard_contractual_clauses', label: s.mechanismOption }]}
            />
            <p id="transfer-mechanism-help" className={mutedText}>
                {s.mechanismOption}
            </p>
        </div>
    );
}

function TransferFields({ identity }: { identity: Identity }) {
    const saved = identity.transfer_mechanism && identity.transfer_destination_countries;
    return (
        <>
            {!saved && <p className={mutedText}>{s.missingForPrivacyPage}</p>}
            <MechanismField identity={identity} />
            <div className="space-y-1">
                <label className={`block ${labelClass}`} htmlFor="transfer_destination_countries">
                    {s.destinationLabel}
                </label>
                <Textarea
                    id="transfer_destination_countries"
                    name="transfer_destination_countries"
                    rows={2}
                    maxLength={300}
                    defaultValue={identity.transfer_destination_countries ?? ''}
                    aria-describedby="transfer-destination-help"
                />
                <p id="transfer-destination-help" className={mutedText}>
                    {s.destinationHelp}{' '}
                    <ExternalLink href="https://datacenters.google/locations/">
                        {s.destinationLocationsLink}
                    </ExternalLink>
                </p>
            </div>
        </>
    );
}

function AssistantFields({ identity }: { identity: Identity }) {
    return (
        <fieldset className="space-y-3 rounded-card border border-border-strong p-4">
            <legend className="px-1 font-medium">{s.title}</legend>
            <p className={mutedText}>{s.details}</p>
            <p className={mutedText}>{s.gates}</p>
            <TransferFields identity={identity} />
            <p className={mutedText}>
                {s.sources}{' '}
                <ExternalLink href="https://business.safety.google/processorterms/">
                    {s.processorTermsLink}
                </ExternalLink>
                {' · '}
                <ExternalLink href={ANPD_RESOLUTION}>{s.anpdResolutionLink}</ExternalLink>
            </p>
            <p className={mutedText}>
                {identity.transfer_basis_confirmed_on
                    ? s.confirmed + ' ' + formatIsoDateBR(identity.transfer_basis_confirmed_on) + '.'
                    : s.notConfirmed}
            </p>
        </fieldset>
    );
}

/** Responsible lawyer, OAB registrations, revocation channel and the website assistant's transfer basis. */
export function IdentityForm({ firmId, identity }: { firmId: number; identity: Identity }) {
    const { revision, onSuccess } = useFormRevision(identity.revision);
    return (
        <Form
            action={`/adm/site-identity/${firmId}`}
            method="patch"
            onSuccess={onSuccess}
            className={`flex flex-col gap-5 ${formCard}`}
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
                    <RegistrationsField identity={identity} error={errors.registrations} />
                    <RevocationFields identity={identity} errors={errors} />
                    <AssistantFields identity={identity} />
                    <RevisionField revision={revision} error={errors.revision} />
                    <Button type="submit" disabled={processing} className="self-start">
                        {processing ? text.saving : text.save}
                    </Button>
                </>
            )}
        </Form>
    );
}
