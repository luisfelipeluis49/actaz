import IntakePracticeArea from '../../components/crm/IntakePracticeArea';
import { useForm } from '@inertiajs/react';
import { IntakeOptIn, PrivacyAcknowledgment, SensitiveDataNotice } from '../../components/crm/IntakeConsent';
import { websiteIntakeOptions } from '../../i18n/crm';
import type { FormEvent } from 'react';

import { ContactDetails, ContactMap } from '../../components/site/ContactDetails';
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
import { InnerHero } from '../../components/site/InnerHero';
import { type PublicSite, usePublicSite } from '../../components/site/publicSite';
import { Container, cx, type } from '../../components/site/ui';
import SiteLayout from '../../layouts/SiteLayout';

/** Names the form only while it is there. Only the demo firm says when it answers. */
function heroText({ demo }: PublicSite, hasForm: boolean) {
    if (demo) {
        return 'Fale com a nossa equipe por telefone, e-mail ou pelo formulário abaixo. Respondemos às mensagens durante o horário de atendimento.';
    }
    return hasForm
        ? 'Fale com o escritório pelos canais desta página ou envie sua mensagem.'
        : 'Página de contato do escritório.';
}

export default function Contact({ publicIdentity }: { publicIdentity: PublicIdentity | null }) {
    const site = usePublicSite();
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

    return (
        <SiteLayout title="Contato" description={`Canais de contato de ${site.name}.`}>
            <InnerHero title="Contato" current="contato" text={heroText(site, publicIdentity !== null)} />

            <section className="py-[clamp(3rem,8dvw,5rem)] lg:pt-[9.375dvw] lg:pb-0">
                <Container
                    className={
                        site.address
                            ? 'grid gap-12 lg:grid-cols-[minmax(0,1fr)_minmax(0,33.542dvw)] lg:gap-[8.542dvw]'
                            : 'lg:max-w-[60rem]'
                    }
                >
                    <div>
                        <h2
                            id="intake-title"
                            className={cx(type.h1, 'text-center text-ink-strong', site.address && 'lg:text-left')}
                        >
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

                    {site.address && <ContactMap address={site.address} />}
                </Container>

                <ContactDetails site={site} />
            </section>
        </SiteLayout>
    );
}
