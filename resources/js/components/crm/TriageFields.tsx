import type { InertiaFormProps } from '@inertiajs/react';

import { type ConsentPurpose, consentPurposeLabels, consentText, crm, practiceAreas, triageText } from '../../i18n/crm';
import { Reveal } from '../motion';
import { FormField, Input, Notice, Section, Select, Textarea } from '../ui';
import { ChoiceField } from './ChoiceField';

export const triageInitial = {
    practice_area: 'outro',
    name: '',
    email: '',
    phone: '',
    subject: '',
    description: '',
    channel: '',
    service_sensitive_data: false,
    newsletter: false,
    consent_text_version: consentText.version,
};

export type TriageForm = InertiaFormProps<typeof triageInitial>;
type FieldsProps = { form: TriageForm };

const areas = Object.entries(practiceAreas).filter(([area]) => area !== 'outro');

function NameField({ form: { data, errors, setData } }: FieldsProps) {
    return (
        <FormField id="name" label={crm.name} error={errors.name} required className="sm:col-span-2">
            <Input
                name="name"
                autoComplete="off"
                maxLength={255}
                value={data.name}
                onChange={(event) => setData('name', event.target.value)}
            />
        </FormField>
    );
}

/** `onIdentityChange`: the e-mail or the phone changed, by which the server looks for a known person. */
export function PersonFields({ form, onIdentityChange }: FieldsProps & { onIdentityChange: () => void }) {
    const { data, errors, setData } = form;
    function setIdentity(field: 'email' | 'phone', value: string) {
        setData(field, value);
        onIdentityChange();
    }
    return (
        <Section title={triageText.person}>
            <div className="grid gap-4 sm:grid-cols-2">
                <NameField form={form} />
                <FormField id="email" label={crm.email} error={errors.email} required={data.newsletter}>
                    <Input
                        name="email"
                        type="email"
                        autoComplete="off"
                        maxLength={255}
                        value={data.email}
                        onChange={(event) => setIdentity('email', event.target.value)}
                    />
                </FormField>
                <FormField id="phone" label={crm.phone} error={errors.phone}>
                    <Input
                        name="phone"
                        type="tel"
                        autoComplete="off"
                        maxLength={50}
                        value={data.phone}
                        onChange={(event) => setIdentity('phone', event.target.value)}
                    />
                </FormField>
            </div>
        </Section>
    );
}

function AreaField({ form }: FieldsProps) {
    return (
        <FormField id="practice_area" label={triageText.area} error={form.errors.practice_area}>
            <Select
                name="practice_area"
                value={form.data.practice_area}
                onChange={(event) => form.setData('practice_area', event.target.value)}
            >
                <option value="outro">{triageText.unknownArea}</option>
                {areas.map(([area, label]) => (
                    <option key={area} value={area}>
                        {label}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

function SubjectField({ form }: FieldsProps) {
    return (
        <FormField id="subject" label={crm.subject} error={form.errors.subject}>
            <Input
                name="subject"
                autoComplete="off"
                maxLength={255}
                value={form.data.subject}
                onChange={(event) => form.setData('subject', event.target.value)}
            />
        </FormField>
    );
}

function DescriptionField({ form }: FieldsProps) {
    return (
        <FormField
            id="description"
            label={crm.description}
            hint={triageText.sensitive}
            error={form.errors.description}
            className="sm:col-span-2"
        >
            <Textarea
                name="description"
                autoComplete="off"
                rows={5}
                maxLength={5000}
                value={form.data.description}
                onChange={(event) => form.setData('description', event.target.value)}
            />
        </FormField>
    );
}

/** What the person needs. Only who does legal triage may write it down. */
export function RequestFields({ form, legal }: FieldsProps & { legal: boolean }) {
    return (
        <Section title={triageText.request}>
            <div className="grid gap-4 sm:grid-cols-2">
                <AreaField form={form} />
                {legal && <SubjectField form={form} />}
                {legal && <DescriptionField form={form} />}
            </div>
        </Section>
    );
}

/** The words the person hears are the ones beside the box that says they agreed. */
function Consent({ purpose, form }: FieldsProps & { purpose: ConsentPurpose }) {
    return (
        <label className="flex cursor-pointer items-start gap-3 rounded-control border border-border p-4 transition-colors hover:border-border-strong has-[:checked]:border-accent has-[:checked]:bg-surface-subtle">
            <input
                type="checkbox"
                name={purpose}
                checked={form.data[purpose]}
                onChange={(event) => form.setData(purpose, event.target.checked)}
                className="ax-focus-ring mt-0.5 size-4 shrink-0 accent-primary"
            />
            <span>
                <span className="block text-sm font-medium text-foreground">{consentPurposeLabels[purpose]}</span>
                <span className="mt-1 block text-sm leading-relaxed text-foreground-muted">{consentText[purpose]}</span>
            </span>
        </label>
    );
}

export function ConsentFields({ form }: FieldsProps) {
    const { data, errors, setData } = form;
    const given = data.service_sensitive_data || data.newsletter;
    return (
        <Section title={crm.consents} description={triageText.readAloud}>
            <div className="space-y-3">
                <Consent purpose="service_sensitive_data" form={form} />
                <Consent purpose="newsletter" form={form} />
                {given && (
                    <Reveal>
                        <div className="pt-2">
                            <ChoiceField
                                label={triageText.channel}
                                name="channel"
                                value={data.channel}
                                choices={[
                                    { value: 'telefone', label: crm.phoneChannel, icon: 'ligacao' },
                                    { value: 'presencial', label: crm.inPerson, icon: 'people' },
                                ]}
                                onChange={(channel) => setData('channel', channel)}
                                error={errors.channel}
                            />
                        </div>
                    </Reveal>
                )}
                {errors.consent_text_version && (
                    <Notice tone="danger" role="alert">
                        {errors.consent_text_version}
                    </Notice>
                )}
            </div>
        </Section>
    );
}
