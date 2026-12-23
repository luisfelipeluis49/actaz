import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { nfseTaxText as tax } from '../../../i18n/nfse-tax';
import { Button, FormField, Input, Select } from '../../ui';
import type { NfseClientAddress, NfseClientDetails, NfseClientQuestions } from './invoicing-types';

const t = text.nfse;

export function TakerDocumentForm({ invoiceId, onSaved }: { invoiceId: number; onSaved: () => void }) {
    const form = useForm({ document_kind: 'cnpj', document: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/erp/financeiro/faturamento/${invoiceId}/nfse/tomador-documento`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onSaved,
        });
    }
    return (
        <form className="grid gap-2 rounded-control border border-border p-3" onSubmit={submit}>
            <p className="text-sm font-semibold text-foreground">{t.takerDocTitle}</p>
            <FormField label={t.takerDocKind} error={form.errors.document_kind}>
                <Select value={form.data.document_kind} onChange={(e) => form.setData('document_kind', e.target.value)}>
                    <option value="cnpj">CNPJ</option>
                    <option value="cpf">CPF</option>
                </Select>
            </FormField>
            <FormField label={t.takerDocValue} error={form.errors.document}>
                <Input required value={form.data.document} onChange={(e) => form.setData('document', e.target.value)} />
            </FormField>
            <Button type="submit" variant="secondary" disabled={form.processing}>
                {t.saveTakerDoc}
            </Button>
        </form>
    );
}

type DetailsProps = {
    invoiceId: number;
    details: NfseClientDetails;
    /** Only what this note needs is asked. */
    questions: NfseClientQuestions;
    onSaved: () => void;
};

const ADDRESS_FIELDS: { key: keyof NfseClientAddress; maxLength: number; optional?: boolean }[] = [
    { key: 'postal_code', maxLength: 9 },
    { key: 'street', maxLength: 50 },
    { key: 'number', maxLength: 10 },
    { key: 'complement', maxLength: 30, optional: true },
    { key: 'district', maxLength: 30 },
    { key: 'city_ibge', maxLength: 7 },
    { key: 'state', maxLength: 2 },
];

const answer = (value: boolean | null) => (value === null ? '' : value ? 'sim' : 'nao');

function useClientDetailsForm({ address, personal_use, public_body_level }: NfseClientDetails) {
    return useForm({
        personal_use: answer(personal_use),
        public_body_level: public_body_level ?? '',
        address_street: address?.street ?? '',
        address_number: address?.number ?? '',
        address_complement: address?.complement ?? '',
        address_district: address?.district ?? '',
        address_city_ibge: address?.city_ibge ?? '',
        address_state: address?.state ?? '',
        address_postal_code: address?.postal_code ?? '',
    });
}

type DetailsForm = ReturnType<typeof useClientDetailsForm>;

function ClientAddressFields({ form }: { form: DetailsForm }) {
    return (
        <div className="grid gap-2 sm:grid-cols-2">
            {ADDRESS_FIELDS.map(({ key, maxLength, optional }) => (
                <FormField key={key} label={t.address[key]} error={form.errors[`address_${key}`]}>
                    <Input
                        required={!optional}
                        maxLength={maxLength}
                        value={form.data[`address_${key}`]}
                        onChange={(e) => form.setData(`address_${key}`, e.target.value)}
                    />
                </FormField>
            ))}
        </div>
    );
}

function PersonalUseField({ form }: { form: DetailsForm }) {
    return (
        <FormField label={t.personalUseLabel} error={form.errors.personal_use}>
            <Select
                required
                value={form.data.personal_use}
                onChange={(e) => form.setData('personal_use', e.target.value)}
            >
                <option value="">{t.personalUseUnset}</option>
                <option value="nao">{t.personalUseNo}</option>
                <option value="sim">{t.personalUseYes}</option>
            </Select>
        </FormField>
    );
}

function PublicBodyField({ form }: { form: DetailsForm }) {
    return (
        <FormField label={tax.publicBody.label} hint={tax.publicBody.hint} error={form.errors.public_body_level}>
            <Select
                required
                value={form.data.public_body_level}
                onChange={(e) => form.setData('public_body_level', e.target.value)}
            >
                <option value="">{tax.publicBody.unset}</option>
                {tax.publicBody.levels.map(({ value, label }) => (
                    <option key={value} value={value}>
                        {label}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

function ClientDetailsForm({ invoiceId, details, questions, onSaved }: DetailsProps) {
    const form = useClientDetailsForm(details);
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/erp/financeiro/faturamento/${invoiceId}/nfse/tomador-dados`, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: onSaved,
        });
    }
    return (
        <form className="grid gap-2" onSubmit={submit}>
            {questions.personal_use && <PersonalUseField form={form} />}
            {questions.public_body && <PublicBodyField form={form} />}
            {questions.address && <ClientAddressFields form={form} />}
            <Button type="submit" variant="secondary" disabled={form.processing}>
                {t.saveClientDetails}
            </Button>
        </form>
    );
}

/** Open while something is missing; closed behind its title once the client is complete. */
export function ClientDetailsSection(props: DetailsProps) {
    const { details, questions } = props;
    const missing =
        (questions.personal_use && details.personal_use === null) ||
        (questions.public_body && details.public_body_level === null) ||
        (questions.address && !details.address);
    if (missing) {
        return (
            <div className="grid gap-2 rounded-control border border-border p-3">
                <p className="text-sm font-semibold text-foreground">{t.clientDetailsTitle}</p>
                <ClientDetailsForm {...props} />
            </div>
        );
    }
    return (
        <details className="rounded-control border border-border p-3">
            <summary className="cursor-pointer text-sm font-medium text-primary">{t.clientDetailsEdit}</summary>
            <div className="mt-2">
                <ClientDetailsForm {...props} />
            </div>
        </details>
    );
}
