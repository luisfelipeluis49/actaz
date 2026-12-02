import { Link } from '@inertiajs/react';

import { CtaBand, InnerHero, Testimonial } from '../../components/site/sections';
import { Button, Container, CroppedImage, cx, type } from '../../components/site/ui';
import statue1 from '../../../images/site/area-statue-1.png';
import statue2 from '../../../images/site/area-statue-2.png';
import arrowRight from '../../../images/site/arrow-right-dark-32.svg';
import dividerVertical from '../../../images/site/divider-vertical-710.svg';
import expertGammaro from '../../../images/site/expert-gammaro.png';
import stepAgreement from '../../../images/site/step-agreement.svg';
import stepComputer from '../../../images/site/step-computer.svg';
import stepHammer from '../../../images/site/step-hammer.svg';
import stepJury from '../../../images/site/step-jury.svg';
import teamGoncalves from '../../../images/site/team-goncalves.png';
import teamHaddad from '../../../images/site/team-haddad.png';
import SiteLayout from '../../layouts/SiteLayout';

type Props = { slug: string; title: string };

// The Figma file uses the same body copy and fee for every practice-area page.
const body = [
    'Estamos preparados para prestar assessoria em contratos e na orientação sobre legislações para transações comerciais em geral. Elaboração e análise de contratos destinados a distribuição de produtos, representações comerciais, prestações de serviços e direito do consumidor.',
    'Consultoria e elaboração de trabalhos focados na legislação específica a que cada cliente esteja sujeito por força de sua atividade empresarial. Representação dos clientes em todos os Tribunais e Juízos Arbitrais brasileiros, em litígios relacionados a Direito Civil, Comercial, Societário, Falimentar e Recuperação Judicial, Tributário, Administrativo, Criminal, Família e Sucessões, Direito do Consumidor, Imobiliário, Propriedade Intelectual, Bancário, além de outras matérias.',
    'Atuação extrajudicial, visando a prevenção de processos judiciais por meio de acordos e transações, de sorte a garantir que os interesses de nossos clientes sejam protegidos em caso de futuras discussões judiciais.',
];

const steps = [
    { label: 'Passo 1', icon: stepJury },
    { label: 'Passo 2', icon: stepAgreement },
    { label: 'Passo 3', icon: stepComputer },
    { label: 'Passo 4', icon: stepHammer },
];

const experts = [
    {
        name: 'Dra. Gammaro',
        role: 'Adovagada Senior Societária',
        src: expertGammaro,
        crop: [43, 0, 583, 873],
        flip: true,
    },
    {
        name: 'Dra. Haddad',
        role: 'Adovagada Senior Associada',
        src: teamHaddad,
        crop: [221, 199, 727, 1091],
        flip: false,
    },
    {
        name: 'Dr. Gonçalves',
        role: 'Adovagado Senior Societário',
        src: teamGoncalves,
        crop: [278, 95, 981, 1471],
        flip: false,
    },
] as const;

export default function PracticeArea({ title }: Props) {
    return (
        <SiteLayout title={title} description={`${title}: ${body[0]}`}>
            <InnerHero title="Detalhes Atuação" current="atuacao" />

            {/* Descrição */}
            <section className="pt-20 xl:pt-[9.375dvw]">
                <Container>
                    <div className="grid gap-10 md:grid-cols-[33.65dvw_1fr] xl:gap-[8.438dvw]">
                        <CroppedImage
                            src={statue1}
                            alt="Detalhe da estátua da justiça"
                            frame={[646, 777]}
                            crop={[314, 39, 1284, 856]}
                            className="rounded-[1rem] md:row-span-2"
                        />
                        <CroppedImage
                            src={statue2}
                            alt="Estatueta da justiça com balança"
                            frame={[788, 393]}
                            crop={[106, 137, 1000, 667]}
                            className="rounded-[1rem]"
                        />
                        <h1 className={cx(type.h1, 'max-w-[27.97dvw] md:self-center')}>{title}</h1>
                    </div>
                    <div className={cx(type.body, 'mt-16 flex flex-col gap-[1.3em] xl:mt-[5.208dvw]')}>
                        {body.map((p) => (
                            <p key={p.slice(0, 24)}>{p}</p>
                        ))}
                    </div>
                    <p className="mt-[3.75rem] font-display">
                        <span className="text-5xl xl:text-[clamp(2.475rem,3.75dvw,4.5rem)]">R$440,99/</span>
                        <span className={type.h6}>consulta</span>
                    </p>
                    <Button href="/agendamento" className="mt-[3.75rem]">
                        Agende uma Conversa
                    </Button>
                </Container>
            </section>

            {/* Processo Legal Simplificado */}
            <section className="py-20 xl:py-[9.375dvw]">
                <Container>
                    <div className="flex flex-col justify-between gap-8 lg:flex-row lg:items-center">
                        <h2 className={type.h1}>Processo Legal Simplificado</h2>
                        <p className={cx(type.body, 'max-w-[31.09dvw]')}>
                            Elaboramos pareceres sobre Direito Processual Brasileiro e sobre as aplicações da legislação
                            brasileira em processos judiciais e arbitrais, bem como oferecendo nosso vasto conhecimento
                            da jurisprudência dos tribunais pátrios acerca das interpretações das normas.
                        </p>
                    </div>
                    <ol className="mt-16 grid grid-cols-2 gap-12 md:grid-cols-4 xl:mt-[6.25dvw]">
                        {steps.map((s) => (
                            <li key={s.label} className="flex flex-col items-center gap-[3.125rem]">
                                <div className="flex aspect-square w-full max-w-[10.42dvw] items-center justify-center bg-navy">
                                    <img src={s.icon} alt="" className="size-[5.729dvw]" />
                                </div>
                                <p className={type.h5}>{s.label}</p>
                            </li>
                        ))}
                    </ol>
                </Container>
            </section>

            {/* Juristas */}
            <section className="pb-20 xl:pb-[9.375dvw]">
                <Container>
                    <div className="flex items-center justify-between gap-6">
                        {/* Figma copy keeps the "Jurisitas" spelling. */}
                        <h2 className={type.h1}>Jurisitas Especialistas:</h2>
                        <Link
                            href="/escritorio"
                            className="flex items-center gap-5 font-display text-xl hover:text-gold xl:text-2xl"
                        >
                            Veja mais
                            <img src={arrowRight} alt="" className="size-8 px-1 py-[0.5419rem]" />
                        </Link>
                    </div>
                    <ul className="mt-16 grid gap-12 md:grid-cols-3 xl:mt-[5.208dvw] xl:flex xl:justify-between">
                        {experts.map((e, i) => (
                            <li key={e.name} className="contents">
                                {i > 0 && (
                                    <img
                                        src={dividerVertical}
                                        alt=""
                                        aria-hidden
                                        className="hidden h-[65.74dvh] w-0.5 xl:block"
                                    />
                                )}
                                <div className="flex flex-col items-center gap-[3.75rem] pt-[1.625rem]">
                                    <CroppedImage
                                        src={e.src}
                                        alt={`Foto de ${e.name}`}
                                        frame={[426, 521]}
                                        crop={[...e.crop]}
                                        flip={e.flip}
                                        className="rounded-[1.25rem]"
                                    />
                                    <div className="flex flex-col items-center gap-5 text-center">
                                        <p className={type.h4}>{e.name}</p>
                                        <p className={type.body}>{e.role}</p>
                                    </div>
                                </div>
                            </li>
                        ))}
                    </ul>
                </Container>
            </section>

            <CtaBand />
            <Testimonial />
        </SiteLayout>
    );
}
