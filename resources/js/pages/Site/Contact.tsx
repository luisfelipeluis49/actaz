import IntakePracticeArea from '../../components/crm/IntakePracticeArea';
import { useForm } from '@inertiajs/react';
import { IntakeOptIn, PrivacyAcknowledgment, SensitiveDataNotice } from '../../components/crm/IntakeConsent';
import { websiteIntakeOptions } from '../../i18n/crm';
import type { FormEvent } from 'react';

import { firm, heroText } from '../../components/site/content';
import {
    Field,
    FormAlert,
    Honeypot,
    SubmitButton,
    TextArea,
    TextInput,
    useWebsiteFormFeedback,
} from '../../components/site/form';
import PublicSiteIdentity, { type PublicIdentity } from '../../components/site/PublicSiteIdentity';
import { siteIdentityText } from '../../i18n/siteIdentity';
import { InnerHero } from '../../components/site/sections';
import { Container, cx, type } from '../../components/site/ui';
import iconCall from '../../../images/site/icon-call-dark.svg';
import iconLocation from '../../../images/site/icon-location-dark.svg';
import iconMessage from '../../../images/site/icon-message-dark.svg';
import iconTime from '../../../images/site/icon-time-dark.svg';
import SiteLayout from '../../layouts/SiteLayout';

const mapAddress = encodeURIComponent(firm.addressShort);
const mapEmbedUrl = `https://maps.google.com/maps?q=${mapAddress}&hl=pt-BR&output=embed`;
const mapDirectionsUrl = `https://www.google.com/maps/dir/?api=1&destination=${mapAddress}`;

export default function Contact({ publicIdentity }: { publicIdentity: PublicIdentity | null }) {
    const form = useForm({
        practice_area: 'outro',
        first_name: '',
        last_name: '',
        phone: '',
        email: '',
        message: '',
        ...websiteIntakeOptions,
        website: '',
    });
    const { data, setData, errors, processing } = form;
    const { formRef, alert, callbacks } = useWebsiteFormFeedback(errors, processing);

    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.post('/contato', {
            preserveScroll: true,
            onSuccess: () => form.reset(),
            ...callbacks,
        });
    };

    const info = [
        { key: 'phone', icon: iconCall, text: firm.phone, href: firm.phoneHref, pad: 'p-[0.2294rem]' },
        {
            key: 'address',
            icon: iconLocation,
            text: keepTogether(firm.addressFull),
            pad: 'px-[0.4rem] py-[0.2294rem]',
        },
        {
            key: 'email',
            icon: iconMessage,
            text: breakableEmail(firm.email),
            href: `mailto:${firm.email}`,
            pad: 'px-[0.1719rem] py-[0.2294rem]',
        },
        { key: 'hours', icon: iconTime, text: firm.hours, pad: 'p-[0.2294rem]' },
    ];

    return (
        <SiteLayout
            title="Contato"
            description="Fale com a Gammaro & Gonçalves: telefone, e-mail, endereço e formulário de contato."
        >
            <InnerHero title="Contato" current="contato" text={heroText.contato} />

            <section className="py-[clamp(3rem,8dvw,5rem)] lg:pt-[9.375dvw] lg:pb-0">
                <Container className="grid gap-12 lg:grid-cols-[minmax(0,1fr)_minmax(0,33.542dvw)] lg:gap-[8.542dvw]">
                    <div>
                        <h2 id="intake-title" className={cx(type.h1, 'text-center text-ink-strong lg:text-left')}>
                            Entre em Contato
                        </h2>
                        {publicIdentity ? (
                            <form
                                aria-labelledby="intake-title"
                                ref={formRef}
                                onSubmit={submit}
                                noValidate
                                className="relative mt-10 flex flex-col gap-8 lg:mt-[4.167dvw] lg:gap-[2.604dvw]"
                            >
                                <PublicSiteIdentity identity={publicIdentity} />
                                <Honeypot value={data.website} onChange={(v) => setData('website', v)} />
                                <div className="flex flex-col gap-8 sm:flex-row lg:gap-[2.604dvw]">
                                    <Field id="first_name" label="Nome*" error={errors.first_name}>
                                        <TextInput
                                            id="first_name"
                                            name="first_name"
                                            autoComplete="given-name"
                                            required
                                            placeholder="Ex.: João"
                                            value={data.first_name}
                                            onChange={(e) => setData('first_name', e.target.value)}
                                            error={errors.first_name}
                                        />
                                    </Field>
                                    <Field id="last_name" label="Sobrenome*" error={errors.last_name}>
                                        <TextInput
                                            id="last_name"
                                            name="last_name"
                                            autoComplete="family-name"
                                            required
                                            placeholder="Ex.: Silva"
                                            value={data.last_name}
                                            onChange={(e) => setData('last_name', e.target.value)}
                                            error={errors.last_name}
                                        />
                                    </Field>
                                </div>
                                <div className="flex flex-col gap-8 sm:flex-row lg:gap-[2.604dvw]">
                                    <Field id="phone" label="Telefone*" error={errors.phone}>
                                        <TextInput
                                            id="phone"
                                            name="phone"
                                            type="tel"
                                            autoComplete="tel"
                                            required
                                            placeholder="Ex.: (11) 91234 - 5678"
                                            value={data.phone}
                                            onChange={(e) => setData('phone', e.target.value)}
                                            error={errors.phone}
                                        />
                                    </Field>
                                    <Field id="email" label="E-mail*" error={errors.email}>
                                        <TextInput
                                            id="email"
                                            name="email"
                                            type="email"
                                            autoComplete="email"
                                            required
                                            placeholder="Ex.: joao.silva@email.com"
                                            value={data.email}
                                            onChange={(e) => setData('email', e.target.value)}
                                            error={errors.email}
                                        />
                                    </Field>
                                </div>
                                <IntakePracticeArea
                                    value={data.practice_area}
                                    onChange={(value) => setData('practice_area', value)}
                                    error={errors.practice_area}
                                />
                                <SensitiveDataNotice id="sensitive-data-notice" />
                                <IntakeOptIn
                                    purpose="service_sensitive_data"
                                    checked={data.service_sensitive_data}
                                    onChange={(checked) => setData('service_sensitive_data', checked)}
                                />
                                <Field
                                    id="message"
                                    label={
                                        <>
                                            Mensagem <span className="font-body text-lg">(opcional)</span>
                                        </>
                                    }
                                    error={errors.message}
                                >
                                    <TextArea
                                        id="message"
                                        name="message"
                                        aria-describedby="sensitive-data-notice"
                                        rows={8}
                                        className="h-[clamp(10rem,13.021dvw,15.625rem)]"
                                        value={data.message}
                                        onChange={(e) => setData('message', e.target.value)}
                                        error={errors.message}
                                    />
                                </Field>
                                <div className="flex flex-col gap-4">
                                    <IntakeOptIn
                                        purpose="newsletter"
                                        checked={data.newsletter}
                                        onChange={(checked) => setData('newsletter', checked)}
                                    />
                                    <PrivacyAcknowledgment
                                        checked={data.privacy_acknowledged}
                                        onChange={(v) => setData('privacy_acknowledged', v)}
                                        error={errors.privacy_acknowledged}
                                    />
                                    <FormAlert message={errors.consent_text_version || alert} />
                                    <SubmitButton disabled={processing}>Enviar Mensagem</SubmitButton>
                                </div>
                            </form>
                        ) : (
                            <p className="mt-8 text-center">{siteIdentityText.unavailable}</p>
                        )}
                    </div>

                    <ContactMap />
                </Container>

                <Container className="@container mt-12 lg:mt-[9.375dvw]">
                    <ul className="grid grid-cols-1 gap-6 @min-[61rem]:grid-cols-[repeat(2,minmax(0,max-content))] @min-[61rem]:justify-between @min-[99.625rem]:grid-cols-[repeat(4,minmax(0,max-content))]">
                        {info.map((i) => (
                            <li
                                key={i.key}
                                className="flex min-w-0 items-center justify-center-safe gap-[0.9375rem] lg:justify-start"
                            >
                                <img src={i.icon} alt="" className={cx('size-11 shrink-0', i.pad)} />
                                {i.href ? (
                                    <a
                                        href={i.href}
                                        className={cx(
                                            type.h6,
                                            'min-w-0 text-ink-strong [overflow-wrap:anywhere] hover:underline hover:underline-offset-4',
                                        )}
                                    >
                                        {i.text}
                                    </a>
                                ) : (
                                    <span className={cx(type.h6, 'min-w-0 text-ink-strong [overflow-wrap:anywhere]')}>
                                        {i.text}
                                    </span>
                                )}
                            </li>
                        ))}
                    </ul>
                </Container>
            </section>
        </SiteLayout>
    );
}

/**
 * Contact details stay on one line whenever they fit and wrap instead of scrolling when they don't (narrow
 * screens, WCAG 1.4.10; user text spacing, 1.4.12). These helpers keep the suite number and postal code whole and
 * put the e-mail's line breaks after "@" and before the top-level domain.
 */
function keepTogether(text: string) {
    return text.split(/(Conj\. \d+|\d{5}-\d{3})/).map((part, index) =>
        index % 2 ? (
            <span key={index} className="whitespace-nowrap">
                {part}
            </span>
        ) : (
            part
        ),
    );
}

function breakableEmail(email: string) {
    const [local, domain] = email.split('@');
    const dot = domain.indexOf('.');
    return (
        <>
            {local}@<wbr />
            {domain.slice(0, dot)}
            <wbr />
            {domain.slice(dot)}
        </>
    );
}

// The Google Maps embed loads for every visitor (owner decision, 2026-12-02; see docs/design/website.md).
function ContactMap() {
    return (
        <div className="mx-auto w-full max-w-[40.25rem] text-center lg:text-left">
            <iframe
                src={mapEmbedUrl}
                title={`Google Maps — ${firm.addressShort}`}
                className="block aspect-[644/950] min-h-[14rem] w-full border-0"
                loading="lazy"
                referrerPolicy="no-referrer"
                allowFullScreen
            />
            <a href={mapDirectionsUrl} target="_blank" rel="noreferrer" className="mt-4 inline-block underline">
                Como chegar pelo Google Maps
            </a>
        </div>
    );
}
