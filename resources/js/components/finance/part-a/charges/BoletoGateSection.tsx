import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { paymentChargeText as t } from '../../../../i18n/finance';
import { Button, Card, FormField, Input } from '../../../ui';
import { checkboxClass, FieldError, MutedText, SectionTitle } from '../shared';
import { type Connection, datePtBr } from './types';

const initialAttestation = {
    provider_confirmed: false,
    provider_on: '',
    provider_reference: '',
    settings_verified: false,
    settings_on: '',
    settings_reference: '',
    dashboard_verified: false,
    dashboard_on: '',
    dashboard_reference: '',
    serasa_verified: false,
    serasa_on: '',
    serasa_reference: '',
};
type Attestation = typeof initialAttestation;
type AttestationState = InertiaFormProps<Attestation>;
type EvidenceKey = 'provider' | 'settings' | 'dashboard' | 'serasa';
type VerifiedField = 'settings_verified' | 'dashboard_verified' | 'serasa_verified';

const evidence = [
    ['provider', t.providerEvidence, 'provider_on', 'provider_reference'],
    ['settings', t.apiEvidence, 'settings_on', 'settings_reference'],
    ['dashboard', t.dashboardEvidence, 'dashboard_on', 'dashboard_reference'],
    ['serasa', t.serasaEvidence, 'serasa_on', 'serasa_reference'],
] as const;

function CheckLine({
    checked,
    onChange,
    children,
}: {
    checked: boolean;
    onChange: (checked: boolean) => void;
    children: string;
}) {
    return (
        <label className="flex items-start gap-2 text-sm sm:col-span-2">
            <input
                className={checkboxClass}
                type="checkbox"
                checked={checked}
                onChange={(event) => onChange(event.target.checked)}
            />
            <span>{children}</span>
        </label>
    );
}

type FieldsetProps = {
    form: AttestationState;
    evidenceKey: EvidenceKey;
    label: string;
    dateField: 'provider_on' | 'settings_on' | 'dashboard_on' | 'serasa_on';
    referenceField: 'provider_reference' | 'settings_reference' | 'dashboard_reference' | 'serasa_reference';
};

function EvidenceFieldset({ form, evidenceKey, label, dateField, referenceField }: FieldsetProps) {
    const verifiedField: VerifiedField | null = evidenceKey === 'provider' ? null : `${evidenceKey}_verified`;
    return (
        <fieldset className="grid gap-3 rounded-card border border-border p-3 sm:col-span-2 sm:grid-cols-2">
            <legend className="px-1 text-sm font-semibold text-foreground">{label}</legend>
            {verifiedField && (
                <CheckLine
                    checked={form.data[verifiedField]}
                    onChange={(checked) => form.setData(verifiedField, checked)}
                >
                    {t.demonstratedDisabled}
                </CheckLine>
            )}
            <FormField label={t.confirmationDate}>
                <Input
                    type="date"
                    value={form.data[dateField]}
                    onChange={(event) => form.setData(dateField, event.target.value)}
                    required
                />
            </FormField>
            <FormField label={t.documentReference}>
                <Input
                    maxLength={120}
                    value={form.data[referenceField]}
                    onChange={(event) => form.setData(referenceField, event.target.value)}
                    required
                />
            </FormField>
        </fieldset>
    );
}

function AttestationErrors({ form }: { form: AttestationState }) {
    const errors = form.errors as unknown as Record<string, string | undefined>;
    return (
        <>
            <FieldError message={errors.attestations} className="sm:col-span-2" />
            {Object.entries(form.errors)
                .filter(([key]) => key.endsWith('_reference'))
                .map(([key, error]) => (
                    <FieldError key={key} message={error} className="sm:col-span-2" />
                ))}
        </>
    );
}

function AttestationForm() {
    const attestation = useForm(initialAttestation);
    function submitAttestation(event: FormEvent) {
        event.preventDefault();
        attestation.post('/erp/financeiro/cobrancas/liberacao-boleto');
    }
    return (
        <form onSubmit={submitAttestation} className="grid gap-3 sm:grid-cols-2">
            <CheckLine
                checked={attestation.data.provider_confirmed}
                onChange={(checked) => attestation.setData('provider_confirmed', checked)}
            >
                {t.writtenConfirmation}
            </CheckLine>
            {evidence.map(([key, label, dateField, referenceField]) => (
                <EvidenceFieldset
                    key={key}
                    form={attestation}
                    evidenceKey={key}
                    label={label}
                    dateField={dateField}
                    referenceField={referenceField}
                />
            ))}
            <AttestationErrors form={attestation} />
            <Button type="submit" variant="secondary" disabled={attestation.processing}>
                {t.recordConfirmation}
            </Button>
        </form>
    );
}

/** Boleto release gate: boleto stays blocked until the four written confirmations are recorded. */
export function BoletoGateSection({ connection }: { connection: Connection }) {
    return (
        <Card as="section" aria-labelledby="boleto-gate-heading" className="grid gap-3 p-4 sm:p-5">
            <SectionTitle id="boleto-gate-heading" size="lg">
                {t.boletoRelease}
            </SectionTitle>
            <MutedText>
                {connection.boleto_liberado
                    ? `${t.confirmationRegistered} ${connection.boleto_confirmed_on ? datePtBr(connection.boleto_confirmed_on) : ''}.`
                    : t.boletoBlocked}
            </MutedText>
            {!connection.boleto_liberado && <AttestationForm />}
        </Card>
    );
}
