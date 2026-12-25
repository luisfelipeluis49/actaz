import type { InputHTMLAttributes } from 'react';

import { clientFormText as text } from '../../../i18n/crm-client';
import { FormField, Input, Notice, RecordPicker, Section } from '../../ui';
import { ChoiceField } from '../ChoiceField';
import type { ClientForm, ClientKind, StoredClient } from './client-form';
import { SameDocumentNotice, useSameDocument } from './SameDocument';

type FieldName = Exclude<keyof ClientForm['data'], 'kind' | 'confirm_same_document'>;
type TextProps = Omit<InputHTMLAttributes<HTMLInputElement>, 'form' | 'name'> & {
    form: ClientForm;
    name: FieldName;
    label: string;
    hint?: string;
};

function TextField({ form, name, label, hint, required, className, ...input }: TextProps) {
    return (
        <FormField
            id={name}
            label={label}
            hint={hint}
            error={form.errors[name]}
            required={required}
            className={className}
        >
            <Input
                name={name}
                autoComplete="off"
                maxLength={255}
                value={form.data[name]}
                onChange={(event) => form.setData(name, event.target.value)}
                {...input}
            />
        </FormField>
    );
}

type FieldsProps = { form: ClientForm; client: StoredClient | null };

/** Another kind has another document, so the number of the old kind leaves the field and comes back with its kind. */
function changeKind({ form, client }: FieldsProps, kind: ClientKind) {
    form.clearErrors('confirm_same_document');
    form.setData((data) => ({
        ...data,
        kind,
        document: kind === client?.kind ? (client.document ?? '') : '',
        confirm_same_document: false,
    }));
}

function KindField(props: FieldsProps) {
    const { data, errors } = props.form;
    return (
        <div className="sm:col-span-2">
            <ChoiceField
                label={text.kind}
                name="kind"
                value={data.kind}
                choices={[
                    { value: 'person', label: text.person },
                    { value: 'company', label: text.company },
                ]}
                onChange={(kind) => changeKind(props, kind)}
                error={errors.kind}
            />
        </div>
    );
}

/** The CPF or CNPJ, with a word about the other contacts that have it. */
function DocumentFields({ form, client }: FieldsProps) {
    const company = form.data.kind === 'company';
    const { known, look, forget } = useSameDocument(client?.id ?? null, client?.document ?? '');
    // Enter saves without leaving the field, so a tick given for one number must not count for the next.
    const retype = (document: string) => {
        forget();
        form.clearErrors('confirm_same_document');
        form.setData((data) => ({ ...data, document, confirm_same_document: false }));
    };
    return (
        <>
            <TextField
                form={form}
                name="document"
                label={company ? text.cnpj : text.cpf}
                hint={text.documentHint}
                inputMode={company ? 'text' : 'numeric'}
                maxLength={30}
                onChange={(event) => retype(event.target.value)}
                onBlur={(event) => look(event.currentTarget.value)}
                className="sm:col-span-2"
            />
            <div className="space-y-3 empty:hidden sm:col-span-2">
                <SameDocumentNotice
                    known={known}
                    refused={form.errors.confirm_same_document}
                    confirmed={form.data.confirm_same_document}
                    onConfirm={(confirmed) => form.setData('confirm_same_document', confirmed)}
                />
                {client?.document_to_review && (
                    <Notice tone="warning">{text.toReview(client.document_to_review)}</Notice>
                )}
            </div>
        </>
    );
}

export function IdentityFields({ form, client }: FieldsProps) {
    const company = form.data.kind === 'company';
    return (
        <Section title={text.who}>
            <div className="grid gap-4 sm:grid-cols-2">
                <KindField form={form} client={client} />
                <TextField
                    form={form}
                    name="name"
                    label={company ? text.companyName : text.name}
                    required
                    className="sm:col-span-2"
                />
                <DocumentFields key={form.data.kind} form={form} client={client} />
                {company && (
                    <TextField
                        form={form}
                        name="contact_person"
                        label={text.contactPerson}
                        hint={text.contactPersonHint}
                        className="sm:col-span-2"
                    />
                )}
            </div>
        </Section>
    );
}

export function ReachFields({ form }: { form: ClientForm }) {
    return (
        <Section title={text.reach}>
            <div className="grid gap-4 sm:grid-cols-2">
                <TextField form={form} name="email" label={text.email} type="email" />
                <TextField form={form} name="phone" label={text.phone} type="tel" maxLength={50} />
            </div>
        </Section>
    );
}

type AddressLine = { name: FieldName; label: string; hint?: string; maxLength: number; className: string };

const ADDRESS: AddressLine[] = [
    { name: 'address_postal_code', label: text.postalCode, maxLength: 9, className: 'sm:col-span-2' },
    { name: 'address_street', label: text.street, maxLength: 120, className: 'sm:col-span-4' },
    { name: 'address_number', label: text.number, hint: text.numberHint, maxLength: 120, className: 'sm:col-span-2' },
    { name: 'address_complement', label: text.complement, maxLength: 120, className: 'sm:col-span-4' },
    { name: 'address_district', label: text.district, maxLength: 120, className: 'sm:col-span-3' },
];

export function AddressFields({ form, client }: FieldsProps) {
    const { data, errors, setData } = form;
    const stored = client?.address?.city_ibge;
    const initial = stored && client?.city ? { id: Number(stored), label: client.city } : null;
    return (
        <Section title={text.address} description={text.addressHint}>
            <div className="grid gap-4 sm:grid-cols-6">
                {ADDRESS.map((field) => (
                    <TextField key={field.name} form={form} {...field} />
                ))}
                <FormField label={text.city} error={errors.address_city_ibge} className="sm:col-span-3">
                    <RecordPicker
                        kind="city"
                        name="address_city_ibge"
                        value={data.address_city_ibge}
                        initial={initial}
                        onChange={(code) => setData('address_city_ibge', code)}
                    />
                </FormField>
            </div>
        </Section>
    );
}
