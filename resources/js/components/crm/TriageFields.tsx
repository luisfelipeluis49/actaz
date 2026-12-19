import type { InertiaFormProps } from '@inertiajs/react';
import { consentText, crm } from '../../i18n/crm';
import { CrmField, crmField } from './Fields';
import { IntakeOptIn, SensitiveDataNotice } from './IntakeConsent';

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

const basicFields = [
    { id: 'name', label: crm.name, type: 'text', autoComplete: 'name', maxLength: 255 },
    { id: 'email', label: crm.email, type: 'email', autoComplete: 'email', maxLength: 255 },
    { id: 'phone', label: crm.phone, type: 'tel', autoComplete: 'tel', maxLength: 50 },
] as const;

export function BasicFields({ form }: { form: TriageForm }) {
    const { data, errors, setData } = form;
    return basicFields.map(({ id, label, type, autoComplete, maxLength }) => (
        <CrmField key={id} id={id} label={label} error={errors[id]}>
            <input
                id={id}
                name={id}
                type={type}
                autoComplete={autoComplete}
                maxLength={maxLength}
                value={data[id]}
                required={id === 'name' || (id === 'email' && data.newsletter)}
                onChange={(event) => setData(id, event.target.value)}
                aria-invalid={errors[id] ? true : undefined}
                aria-describedby={errors[id] ? `${id}-error` : undefined}
                className={crmField}
            />
        </CrmField>
    ));
}

const notice = 'triage-sensitive-notice';

function SensitiveFields({ form }: { form: TriageForm }) {
    const { data, errors, setData } = form;
    return (
        <>
            <CrmField id="subject" label={crm.subject} error={errors.subject}>
                <input
                    id="subject"
                    name="subject"
                    autoComplete="off"
                    maxLength={255}
                    value={data.subject}
                    onChange={(event) => setData('subject', event.target.value)}
                    aria-invalid={errors.subject ? true : undefined}
                    aria-describedby={errors.subject ? `${notice} subject-error` : notice}
                    className={crmField}
                />
            </CrmField>
            <CrmField id="description" label={crm.description} error={errors.description}>
                <textarea
                    id="description"
                    name="description"
                    autoComplete="off"
                    rows={5}
                    maxLength={5000}
                    value={data.description}
                    onChange={(event) => setData('description', event.target.value)}
                    aria-invalid={errors.description ? true : undefined}
                    aria-describedby={errors.description ? `${notice} description-error` : notice}
                    className={crmField}
                />
            </CrmField>
        </>
    );
}

function ChannelSelect({ form }: { form: TriageForm }) {
    const { data, errors, setData } = form;
    return (
        <CrmField id="channel" label={crm.channel} error={errors.channel}>
            <select
                id="channel"
                name="channel"
                value={data.channel}
                onChange={(event) => setData('channel', event.target.value)}
                aria-invalid={errors.channel ? true : undefined}
                aria-describedby={errors.channel ? 'channel-error' : undefined}
                required
                className={crmField}
            >
                <option value="">{crm.selectChannel}</option>
                <option value="telefone">{crm.phoneChannel}</option>
                <option value="presencial">{crm.inPerson}</option>
            </select>
        </CrmField>
    );
}

/** Legal triage only: sensitive-data consent, subject/description and the consent channel. */
export function LegalTriageFields({ form }: { form: TriageForm }) {
    const { data, errors, setData } = form;
    const needsChannel = data.service_sensitive_data || data.newsletter;
    return (
        <>
            <SensitiveDataNotice id={notice} staff />
            <IntakeOptIn
                purpose="service_sensitive_data"
                checked={data.service_sensitive_data}
                onChange={(checked) => setData('service_sensitive_data', checked)}
            />
            <SensitiveFields form={form} />
            <IntakeOptIn
                purpose="newsletter"
                checked={data.newsletter}
                onChange={(checked) => setData('newsletter', checked)}
            />
            {needsChannel && <ChannelSelect form={form} />}
            {errors.consent_text_version && (
                <p role="alert" className="text-sm font-medium text-danger">
                    {errors.consent_text_version}
                </p>
            )}
        </>
    );
}
