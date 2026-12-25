import { Link } from '@inertiajs/react';

import { ClosingBand } from '../../components/site/ClosingBand';
import { areaHref, usePublicSite } from '../../components/site/publicSite';
import { ExperienceSection, ValuesSection } from '../../components/site/sections';
import { Button, Container, CroppedImage, cx, Eyebrow, Line, type } from '../../components/site/ui';
import arrowRight from '../../../images/site/arrow-right-light.svg';
import divider479 from '../../../images/site/divider-479.svg';
import divider479b from '../../../images/site/divider-479-b.svg';
import dividerWhite from '../../../images/site/divider-white-665.svg';
import heroDivider from '../../../images/site/hero-divider.svg';
import homeHero from '../../../images/site/home-hero.webp';
import officeStatue from '../../../images/site/office-statue.webp';
import services from '../../../images/site/services.webp';
import specialty1 from '../../../images/site/specialty-1.webp';
import specialty2 from '../../../images/site/specialty-2.webp';
import specialty3 from '../../../images/site/specialty-3.webp';
import teamGammaro from '../../../images/site/team-gammaro.webp';
import teamGoncalves from '../../../images/site/team-goncalves.webp';
import teamHaddad from '../../../images/site/team-haddad.webp';
import teamLeticia from '../../../images/site/team-leticia.webp';
import SiteLayout, { SiteHeader } from '../../layouts/SiteLayout';

const team = [
    {
        name: 'Dra. Gammaro',
        role: 'Adovagada Senior Societária',
        src: teamGammaro,
        crop: [104, 11, 485, 726],
        flip: false,
    },
    {
        name: 'Dr. Gonçalves',
        role: 'Adovagado Senior Societário',
        src: teamGoncalves,
        crop: [266, 93, 880, 1320],
        flip: false,
    },
    { name: 'Letícia Silveira', role: 'Analista Paralegal', src: teamLeticia, crop: [34, 0, 513, 700], flip: true },
    {
        name: 'Dra. Haddad',
        role: 'Advogada Senior Associada',
        src: teamHaddad,
        crop: [242, 199, 700, 1050],
        flip: false,
    },
] as const;

const specialties = [
    {
        title: 'Apuração e revisão de irregularidades',
        text: 'Investigamos fraudes e irregularidades para garantir a integridade da sua empresa.',
        src: specialty1,
        crop: [245, 203, 929, 620],
        divider: divider479,
    },
    {
        title: 'Estratégia de otimização da forma de trabalho',
        text: 'Otimizamos processos para aumentar sua produtividade e reduzir custos.',
        src: specialty2,
        crop: [24, 69, 779, 521],
        divider: divider479b,
    },
    {
        title: 'Instauração de sindicância interna',
        text: 'Conduzimos sindicâncias internas com imparcialidade, transparência e segurança.',
        src: specialty3,
        crop: [-1, 99, 879, 501],
        divider: divider479b,
    },
] as const;

/** The home page designed for the demo firm. */
export default function Home() {
    const { demo, practice_areas: practiceAreas } = usePublicSite();
    return (
        <SiteLayout
            title="Advocacia empresarial em São Paulo"
            description="Gammaro & Gonçalves é um escritório de advocacia com visão de negócios e foco em resultados, especializado em soluções personalizadas para empresas."
        >
            {/* Hero */}
            <section className="relative rounded-b-[1rem] bg-navy pb-16 lg:min-h-[53.385dvw] lg:pt-[12.656dvw] lg:pb-[8.8dvw]">
                <div className="lg:absolute lg:inset-x-0 lg:top-0">
                    <SiteHeader current="home" />
                </div>
                <Container className="mt-12 grid items-start gap-10 lg:mt-0 lg:grid-cols-[minmax(0,1035fr)_minmax(0,465fr)] lg:gap-x-[5dvw]">
                    <div className="relative z-10 flex min-w-0 flex-col items-center gap-10 text-center text-white lg:items-start lg:gap-[5.208dvw] lg:text-left">
                        <h1 className={type.display}>
                            Soluções estratégicas para o seu <span className="text-gold">sucesso</span> empresarial
                        </h1>
                        <Line src={heroDivider} className="w-[24dvw] max-w-full" />
                        <Button href="/agendamento" className="lg:px-[1.042dvw] lg:py-[max(0.5rem,0.521dvw)]">
                            Agende uma Conversa
                        </Button>
                    </div>
                    <p
                        className={cx(
                            type.body,
                            'mx-auto max-w-[32rem] text-center text-white lg:mt-[2.813dvw] lg:text-left lg:leading-[1.28]',
                        )}
                    >
                        Gammaro &amp; Gonçalves é um escritório de advocacia com visão de negócios e foco em resultados,
                        especializado em desenvolver soluções personalizadas para empresas de diversos seguimentos da
                        economia nacional.
                    </p>
                    <div className="mx-auto w-full max-w-[62.3125rem] lg:absolute lg:top-[max(28.958dvw,21rem)] lg:right-[max(8.333dvw,calc((100%-99.75rem)/2))] lg:w-[51.927dvw]">
                        <CroppedImage
                            src={homeHero}
                            alt="Estátua da justiça com balança"
                            frame={[997, 610]}
                            crop={[114, 6, 1179, 782]}
                            flip
                            className="rounded-[clamp(0.75rem,1.042dvw,1.25rem)]"
                        />
                    </div>
                </Container>
            </section>

            <div className="lg:pt-[8.385dvw]">
                <ValuesSection />
            </div>

            {/* Escritório */}
            <section className="pb-16 lg:pt-[3.542dvw] lg:pb-0">
                <Container className="grid items-start gap-10 lg:grid-cols-[min(44.792dvw,53.75rem)_min(45.365dvw,54.4375rem)] lg:gap-[min(1.146dvw,1.375rem)]">
                    <div className="flex min-w-0 flex-col items-center gap-8 text-center lg:items-start lg:gap-[3.125dvw] lg:text-left">
                        <div className="flex flex-col gap-4 lg:gap-[1.563dvw]">
                            <Eyebrow>Escritório</Eyebrow>
                            <h2 className={type.h1}>
                                Resultado e excelência na prestação do serviço são nossos Pilares
                            </h2>
                        </div>
                        <p className={cx(type.body, 'max-w-prose lg:max-w-[max(25.47dvw,19rem)] lg:leading-[1.28]')}>
                            {demo?.team_intro}
                        </p>
                        <Button href="/escritorio" variant="navy" wide>
                            Detalhes
                        </Button>
                    </div>
                    <CroppedImage
                        src={officeStatue}
                        alt="Estátua da justiça"
                        frame={[871, 778]}
                        crop={[0, 294.928, 1172.248, 1706.007]}
                        flip
                        className="mx-auto rounded-tl-[clamp(1rem,5.208dvw,6.25rem)] lg:mx-0"
                    />
                </Container>
            </section>

            {/* Serviços */}
            <section className="rounded-b-[1rem] bg-navy py-20 text-white xl:py-[6.25dvw]">
                <Container className="grid items-center gap-12 xl:grid-cols-[minmax(0,1fr)_34.64dvw]">
                    <div className="relative">
                        <CroppedImage
                            src={services}
                            alt=""
                            frame={[733, 317]}
                            crop={[134, 382, 1049, 699]}
                            className="rounded-t-[1.25rem] rounded-b-[1rem]"
                        />
                        <h2 className={cx(type.h1, 'mt-8')}>Serviços profissionais a disposição da sua empresa</h2>
                    </div>
                    <ul className="flex flex-col gap-[2.125rem]">
                        {practiceAreas.slice(0, 4).map((a, i) => (
                            <li key={a.slug} className="flex flex-col gap-[2.125rem]">
                                {i > 0 && <Line src={dividerWhite} className="w-full" />}
                                <Link href={areaHref(a.slug)} className="group flex items-center gap-[4.479dvw]">
                                    <span className={cx(type.h5, 'flex-1 group-hover:text-gold')}>{a.title}</span>
                                    <img
                                        src={arrowRight}
                                        alt=""
                                        className="size-12 px-1.5 py-[0.8125rem] transition-transform group-hover:translate-x-1"
                                    />
                                </Link>
                            </li>
                        ))}
                    </ul>
                </Container>
            </section>

            {/* Equipe */}
            <section className="py-20 xl:pt-[11.93dvw] xl:pb-[9.375dvw]">
                <Container>
                    <div className="mx-auto flex max-w-[61.98dvw] flex-col items-center gap-5 text-center">
                        <Eyebrow>Equipe</Eyebrow>
                        <h2 className={type.h1}>Conheça nossa equipe de juristas e conselheiros</h2>
                    </div>
                    <ul className="mt-16 grid gap-12 sm:grid-cols-2 xl:mt-[5.208dvw] xl:grid-cols-4 xl:gap-[3.542dvw]">
                        {team.map((m) => (
                            <li key={m.name} className="flex flex-col items-center gap-[3.125rem]">
                                <CroppedImage
                                    src={m.src}
                                    alt={`Foto de ${m.name}`}
                                    frame={[348, 457]}
                                    crop={[...m.crop]}
                                    flip={m.flip}
                                    className="rounded-[1.25rem]"
                                />
                                <div className="flex flex-col items-center gap-5 text-center">
                                    <p className={type.h4}>{m.name}</p>
                                    <p className={type.body}>{m.role}</p>
                                </div>
                            </li>
                        ))}
                    </ul>
                </Container>
            </section>

            <ClosingBand />
            <div className="xl:pt-[4.844dvw]">
                <ExperienceSection />
            </div>

            {/* Especialidades */}
            <section className="py-20 xl:pt-[4.167dvw] xl:pb-[4.167dvw]">
                <Container>
                    <div className="mx-auto flex max-w-[72.92dvw] flex-col items-center gap-5 text-center">
                        <Eyebrow>Especialidades</Eyebrow>
                        <h2 className={type.h1}>
                            triagem e estudo <br className="hidden xl:inline" />
                            em empresas e departamentos
                        </h2>
                    </div>
                    <ul className="mt-16 grid gap-16 md:grid-cols-3 md:gap-8 xl:mt-[5.208dvw] xl:gap-20">
                        {specialties.map((s) => (
                            <li key={s.title} className="flex flex-col gap-10">
                                <CroppedImage
                                    src={s.src}
                                    alt=""
                                    frame={[479, 402]}
                                    crop={[...s.crop]}
                                    className="rounded-t-[1.875rem]"
                                />
                                <h3 className={type.h4}>{s.title}</h3>
                                <Line src={s.divider} className="w-full" />
                                <p className={type.body}>{s.text}</p>
                                <Button href="/atuacao" variant="navy" wide>
                                    Detalhes
                                </Button>
                            </li>
                        ))}
                    </ul>
                </Container>
            </section>
        </SiteLayout>
    );
}
