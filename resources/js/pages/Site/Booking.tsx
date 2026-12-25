import IntakePracticeArea from '../../components/crm/IntakePracticeArea';
import PublicSiteIdentity, { type PublicIdentity } from '../../components/site/PublicSiteIdentity';
import { siteIdentityText } from '../../i18n/siteIdentity';
import { useForm } from '@inertiajs/react';
import { IntakeOptIn, PrivacyAcknowledgment, SensitiveDataNotice } from '../../components/crm/IntakeConsent';
import { websiteIntakeOptions } from '../../i18n/crm';
import type { FormEvent } from 'react';

import { ClosingBand } from '../../components/site/ClosingBand';
import {
    Field,
    FormAlert,
    Honeypot,
    Select,
    SubmitButton,
    TextArea,
    TextInput,
    useWebsiteFormFeedback,
} from '../../components/site/form';
import { InnerHero } from '../../components/site/InnerHero';
import { usePublicSite } from '../../components/site/publicSite';
import { Container, cx, type } from '../../components/site/ui';
import SiteLayout from '../../layouts/SiteLayout';

// The server knows it as the area of a request that fits no published area.
const OTHER_AREA = 'outro';
const slots = ['09:00', '10:00', '11:00', '12:00', '13:00', '14:00', '15:00', '16:00', '17:00'];

export default function Booking({ publicIdentity }: { publicIdentity: PublicIdentity | null }) {
    const { name, practice_areas, demo } = usePublicSite();
    const areas = practice_areas.toSorted((one, next) => one.title.localeCompare(next.title, 'pt-BR'));
    const hasAreas = areas.length > 0;
    const heroText = publicIdentity
        ? `Escolha ${hasAreas ? 'a área, a data' : 'a data'} e o horário de sua preferência. Nossa equipe confirmará o atendimento pelo telefone ou e-mail informado.`
        : 'Os pedidos de agendamento pelo site estão fechados.';
    const form = useForm({
        practice_area: 'outro',
        name: '',
        email: '',
        phone: '',
        area: hasAreas ? '' : OTHER_AREA,
        date: '',
        time: '',
        message: '',
        ...websiteIntakeOptions,
        website: '',
    });
    const { data, setData, errors, processing } = form;
    const { formRef, alert, callbacks } = useWebsiteFormFeedback(errors, processing);

    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.post('/agendamento', {
            preserveScroll: true,
            onSuccess: () => form.reset(),
            ...callbacks,
        });
    };

    return (
        <SiteLayout title="Agendamento" description={`Pedido de agendamento de consulta com ${name}.`}>
            <InnerHero title="Agendamento" current="agendamento" text={heroText} />

            <section className="py-[clamp(3rem,8dvw,5rem)] lg:py-[9.375dvw]">
                <Container>
                    <h2 id="intake-title" className={cx(type.h1, 'text-center text-ink-strong')}>
                        Vamos marcar uma Consulta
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
                            <div className="flex flex-col gap-8 md:flex-row lg:gap-[2.604dvw]">
                                <Field id="name" label="Nome*" error={errors.name}>
                                    <TextInput
                                        id="name"
                                        name="name"
                                        autoComplete="name"
                                        required
                                        placeholder="Ex.: João Silva"
                                        value={data.name}
                                        onChange={(e) => setData('name', e.target.value)}
                                        error={errors.name}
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
                            <div className="flex flex-col gap-8 md:flex-row lg:gap-[2.604dvw]">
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
                                {hasAreas && (
                                    <Field id="area" label="Áreas de Atuação*" error={errors.area}>
                                        <Select
                                            id="area"
                                            name="area"
                                            required
                                            placeholder="Escolha as áreas relevantes"
                                            value={data.area}
                                            onChange={(e) => setData('area', e.target.value)}
                                            error={errors.area}
                                        >
                                            {areas.map((a) => (
                                                <option key={a.slug} value={a.slug}>
                                                    {a.title}
                                                </option>
                                            ))}
                                            <option value={OTHER_AREA}>Outro assunto</option>
                                        </Select>
                                    </Field>
                                )}
                            </div>
                            <div className="flex flex-col gap-8 md:flex-row lg:gap-[2.604dvw]">
                                <Field id="date" label="Datas*" error={errors.date}>
                                    <TextInput
                                        id="date"
                                        name="date"
                                        type="date"
                                        required
                                        value={data.date}
                                        onChange={(e) => setData('date', e.target.value)}
                                        error={errors.date}
                                    />
                                </Field>
                                <Field
                                    id="time"
                                    label={demo ? 'Horários Disponíveis*' : 'Horário de preferência*'}
                                    error={errors.time}
                                >
                                    <Select
                                        id="time"
                                        name="time"
                                        required
                                        placeholder="Escolha horário"
                                        value={data.time}
                                        onChange={(e) => setData('time', e.target.value)}
                                        error={errors.time}
                                    >
                                        {slots.map((s) => (
                                            <option key={s} value={s}>
                                                {s}
                                            </option>
                                        ))}
                                    </Select>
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
                                    rows={6}
                                    className="h-[clamp(9rem,10.417dvw,12.5rem)]"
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
                                <SubmitButton disabled={processing}>Agendar Consulta</SubmitButton>
                            </div>
                        </form>
                    ) : (
                        <p className="mt-8 text-center">{siteIdentityText.unavailable}</p>
                    )}
                </Container>
            </section>

            <ClosingBand />
        </SiteLayout>
    );
}
