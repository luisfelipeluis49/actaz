import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { firm } from '../../components/site/content';
import { ConsentCheckbox, Field, Honeypot, SubmitButton, TextArea, TextInput } from '../../components/site/form';
import { InnerHero } from '../../components/site/sections';
import { Container, cx, type } from '../../components/site/ui';
import iconCall from '../../../images/site/icon-call-dark.svg';
import iconLocation from '../../../images/site/icon-location-dark.svg';
import iconMessage from '../../../images/site/icon-message-dark.svg';
import iconTime from '../../../images/site/icon-time-dark.svg';
import mapPin from '../../../images/site/map-pin.svg';
import map from '../../../images/site/map.png';
import SiteLayout from '../../layouts/SiteLayout';

export default function Contact() {
    const form = useForm({
        first_name: '',
        last_name: '',
        phone: '',
        email: '',
        message: '',
        lgpd_consent: false,
        website: '',
    });
    const { data, setData, errors, processing } = form;

    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.post('/contato', { preserveScroll: true, onSuccess: () => form.reset() });
    };

    const info = [
        { icon: iconCall, text: firm.phone, href: firm.phoneHref, pad: 'p-[0.2294rem]' },
        { icon: iconLocation, text: firm.addressFull, pad: 'px-[0.4rem] py-[0.2294rem]' },
        { icon: iconMessage, text: firm.email, href: `mailto:${firm.email}`, pad: 'px-[0.1719rem] py-[0.2294rem]' },
        { icon: iconTime, text: firm.hours, pad: 'p-[0.2294rem]' },
    ];

    return (
        <SiteLayout
            title="Contato"
            description="Fale com a Gammaro & Gonçalves: telefone, e-mail, endereço e formulário de contato."
        >
            <InnerHero title="Contato" current="contato" />

            <section className="py-20 xl:pt-[9.375dvw] xl:pb-0">
                <Container className="grid gap-16 lg:grid-cols-[minmax(0,1fr)_minmax(0,33.54dvw)] lg:justify-between">
                    <div>
                        <h2 className={cx(type.h1, 'text-ink-strong')}>Entre em Contato</h2>
                        <form
                            onSubmit={submit}
                            noValidate
                            className="relative mt-16 flex flex-col gap-[3.125rem] xl:mt-[5.208dvw]"
                        >
                            <Honeypot value={data.website} onChange={(v) => setData('website', v)} />
                            <div className="flex flex-col gap-[3.125rem] sm:flex-row">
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
                            <div className="flex flex-col gap-[3.125rem] sm:flex-row">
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
                                    rows={8}
                                    className="h-[23.15dvh]"
                                    value={data.message}
                                    onChange={(e) => setData('message', e.target.value)}
                                    error={errors.message}
                                />
                            </Field>
                            <ConsentCheckbox
                                checked={data.lgpd_consent}
                                onChange={(v) => setData('lgpd_consent', v)}
                                error={errors.lgpd_consent}
                            />
                            <SubmitButton disabled={processing}>Enviar Mensagem</SubmitButton>
                        </form>
                    </div>

                    <div className="relative aspect-[644/950] w-full max-w-[33.54dvw]">
                        <img
                            src={map}
                            alt={`Mapa: ${firm.addressFull}`}
                            className="absolute inset-0 size-full object-cover"
                        />
                        <img
                            src={mapPin}
                            alt=""
                            aria-hidden
                            className="absolute size-[3.375rem] px-[0.5312rem] py-[0.2812rem]"
                            style={{ left: '32.8%', top: '38.5%' }}
                        />
                    </div>
                </Container>

                <Container className="mt-16 xl:mt-[9.375dvw]">
                    <ul className="flex flex-col gap-6 xl:flex-row xl:items-end xl:justify-between">
                        {info.map((i) => (
                            <li key={i.text} className="flex min-w-0 items-center gap-[0.9375rem]">
                                <img src={i.icon} alt="" className={cx('size-11 shrink-0', i.pad)} />
                                {i.href ? (
                                    <a
                                        href={i.href}
                                        className={cx(type.h6, 'text-ink-strong break-all hover:text-gold xl:text-2xl')}
                                    >
                                        {i.text}
                                    </a>
                                ) : (
                                    <span className={cx(type.h6, 'text-ink-strong')}>{i.text}</span>
                                )}
                            </li>
                        ))}
                    </ul>
                </Container>
            </section>
        </SiteLayout>
    );
}
