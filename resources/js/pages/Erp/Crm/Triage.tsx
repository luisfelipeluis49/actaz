import IntakePracticeArea from '../../../components/crm/IntakePracticeArea';
import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { CrmField, crmButton, crmField } from '../../../components/crm/Fields';
import { IntakeOptIn, SensitiveDataNotice } from '../../../components/crm/IntakeConsent';
import { consentText, crm } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

const basicFields = [
    { id: 'name', label: crm.name, type: 'text', autoComplete: 'name', maxLength: 255 },
    { id: 'email', label: crm.email, type: 'email', autoComplete: 'email', maxLength: 255 },
    { id: 'phone', label: crm.phone, type: 'tel', autoComplete: 'tel', maxLength: 50 },
] as const;

export default function Triage({ firm, legal_triage }: { firm: { name: string }; legal_triage: boolean }) {
    const { data, errors, setData, post, processing } = useForm({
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
    });
    const needsChannel = data.service_sensitive_data || data.newsletter;
    const title = legal_triage ? crm.triage : crm.newLead;

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        post('/erp/crm/contacts');
    }

    return (
        <ErpLayout firmName={firm.name} title={title}>
            <Head title={title} />
            <Link href="/erp/crm/contacts" className="mb-4 inline-block text-sm underline underline-offset-2">
                {crm.back}
            </Link>
            <form onSubmit={submit} className="max-w-3xl space-y-4 rounded-lg border border-slate-200 bg-white p-5">
                {basicFields.map(({ id, label, type, autoComplete, maxLength }) => (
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
                ))}
                <IntakePracticeArea
                    value={data.practice_area}
                    onChange={(value) => setData('practice_area', value)}
                    error={errors.practice_area}
                />
                {legal_triage && (
                    <>
                        <SensitiveDataNotice id="triage-sensitive-notice" staff />
                        <IntakeOptIn
                            purpose="service_sensitive_data"
                            checked={data.service_sensitive_data}
                            onChange={(checked) => setData('service_sensitive_data', checked)}
                        />
                        <CrmField id="subject" label={crm.subject} error={errors.subject}>
                            <input
                                id="subject"
                                name="subject"
                                autoComplete="off"
                                maxLength={255}
                                value={data.subject}
                                onChange={(event) => setData('subject', event.target.value)}
                                aria-invalid={errors.subject ? true : undefined}
                                aria-describedby={
                                    errors.subject ? 'triage-sensitive-notice subject-error' : 'triage-sensitive-notice'
                                }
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
                                aria-describedby={
                                    errors.description
                                        ? 'triage-sensitive-notice description-error'
                                        : 'triage-sensitive-notice'
                                }
                                className={crmField}
                            />
                        </CrmField>
                        <IntakeOptIn
                            purpose="newsletter"
                            checked={data.newsletter}
                            onChange={(checked) => setData('newsletter', checked)}
                        />
                        {needsChannel && (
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
                        )}
                        {errors.consent_text_version && (
                            <p role="alert" className="text-sm text-red-700">
                                {errors.consent_text_version}
                            </p>
                        )}
                    </>
                )}
                <button type="submit" disabled={processing} className={crmButton}>
                    {processing ? crm.saving : crm.save}
                </button>
            </form>
        </ErpLayout>
    );
}
