import { Link } from '@inertiajs/react';

import { ClosingBand } from '../../components/site/ClosingBand';
import { InnerHero } from '../../components/site/InnerHero';
import { Button, Container, CroppedImage, cx, type } from '../../components/site/ui';
import statue1 from '../../../images/site/area-statue-1.webp';
import statue2 from '../../../images/site/area-statue-2.webp';
import arrowRight from '../../../images/site/arrow-right-dark-32.svg';
import dividerVertical from '../../../images/site/divider-vertical-710.svg';
import expertGammaro from '../../../images/site/expert-gammaro.webp';
import stepAgreement from '../../../images/site/step-agreement.svg';
import stepArrow from '../../../images/site/step-arrow.svg';
import stepComputer from '../../../images/site/step-computer.svg';
import stepHammer from '../../../images/site/step-hammer.svg';
import stepJury from '../../../images/site/step-jury.svg';
import teamGoncalves from '../../../images/site/team-goncalves.webp';
import teamHaddad from '../../../images/site/team-haddad.webp';
import { demoHeroText } from '../../components/site/demo/content';
import SiteLayout from '../../layouts/SiteLayout';

type Props = { slug: string; title: string };

// The Figma file uses the same body copy for every practice-area page.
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

/** The page of one area, designed for the demo firm. */
export default function PracticeArea({ title }: Props) {
    return (
        <SiteLayout title={title} description={`${title}: ${body[0]}`}>
            <InnerHero title="Detalhes Atuação" current="atuacao" text={demoHeroText.atuacaoDetalhe} />

            {/* Descrição */}
            <section className="pt-[clamp(3rem,8dvw,5rem)] lg:pt-[9.375dvw]">
                <Container className="text-center lg:text-left">
                    <div className="grid gap-8 md:grid-cols-[33.646dvw_minmax(0,1fr)] lg:gap-x-[8.438dvw] lg:gap-y-0">
                        <CroppedImage
                            src={statue1}
                            alt="Detalhe da estátua da justiça"
                            frame={[646, 777]}
                            crop={[314, 39, 1284, 856]}
                            className="mx-auto rounded-[clamp(0.75rem,2.083dvw,2.5rem)] md:row-span-2 md:mx-0"
                        />
                        <CroppedImage
                            src={statue2}
                            alt="Estatueta da justiça com balança"
                            frame={[788, 393]}
                            crop={[106, 137, 1000, 667]}
                            className="mx-auto rounded-[clamp(0.75rem,2.083dvw,2.5rem)] md:mx-0"
                        />
                        <h2
                            className={cx(
                                type.h1,
                                'wrap-break-word md:self-start lg:mt-[4.531dvw] lg:max-w-[27.969dvw]',
                            )}
                        >
                            {title}
                        </h2>
                    </div>
                    <div
                        className={cx(type.body, 'mt-12 flex flex-col gap-[1.3em] lg:mt-[5.208dvw] lg:leading-[1.28]')}
                    >
                        {body.map((p) => (
                            <p key={p.slice(0, 24)}>{p}</p>
                        ))}
                    </div>
                    <Button href="/agendamento" className="mt-[clamp(2rem,3.125dvw,3.75rem)]">
                        Agende uma Conversa
                    </Button>
                </Container>
            </section>

            {/* Processo Legal Simplificado */}
            <section className="py-20 lg:pt-[6.979dvw] lg:pb-[9.375dvw]">
                <Container className="text-center lg:text-left">
                    <div className="flex flex-col justify-between gap-8 lg:flex-row lg:items-center">
                        <h2 className={type.h1}>Processo Legal Simplificado</h2>
                        <p
                            className={cx(
                                type.body,
                                'mx-auto max-w-prose lg:mx-0 lg:max-w-[31.094dvw] lg:leading-[1.28]',
                            )}
                        >
                            Elaboramos pareceres sobre Direito Processual Brasileiro e sobre as aplicações da legislação
                            brasileira em processos judiciais e arbitrais, bem como oferecendo nosso vasto conhecimento
                            da jurisprudência dos tribunais pátrios acerca das interpretações das normas.
                        </p>
                    </div>
                    <div className="relative mt-12 lg:mt-[5.208dvw]">
                        <ol className="grid grid-cols-2 gap-10 md:grid-cols-4 lg:grid-cols-[repeat(4,10.417dvw)] lg:justify-between lg:gap-0 lg:pr-[1.771dvw]">
                            {steps.map((s) => (
                                <li
                                    key={s.label}
                                    className="flex flex-col items-center gap-[clamp(1rem,2.604dvw,3.125rem)] lg:even:pt-[18.073dvw]"
                                >
                                    <div className="flex aspect-square w-[clamp(4rem,10.417dvw,12.5rem)] items-center justify-center bg-navy">
                                        <img src={s.icon} alt="" className="size-[55%]" />
                                    </div>
                                    <p className={type.h5}>{s.label}</p>
                                </li>
                            ))}
                        </ol>
                        <img
                            src={stepArrow}
                            alt=""
                            aria-hidden
                            className="absolute top-[18.073dvw] left-[7.344dvw] hidden w-[13.079dvw] lg:block"
                        />
                        <img
                            src={stepArrow}
                            alt=""
                            aria-hidden
                            className="absolute top-[2.604dvw] left-[29.896dvw] hidden w-[13.079dvw] -scale-y-100 lg:block"
                        />
                        <img
                            src={stepArrow}
                            alt=""
                            aria-hidden
                            className="absolute top-[18.073dvw] left-[52.969dvw] hidden w-[13.079dvw] lg:block"
                        />
                    </div>
                </Container>
            </section>

            {/* Juristas */}
            <section className="pb-20 lg:pb-[9.375dvw]">
                <Container>
                    <div className="flex flex-col items-center justify-between gap-6 text-center lg:flex-row lg:text-left">
                        {/* Figma copy keeps the "Jurisitas" spelling. */}
                        <h2 className={type.h1}>Jurisitas Especialistas:</h2>
                        <Link
                            href="/escritorio"
                            className="flex items-center gap-5 font-display text-xl hover:underline hover:underline-offset-4 xl:text-2xl"
                        >
                            <span>
                                Veja mais<span className="sr-only"> sobre os especialistas do escritório</span>
                            </span>
                            <img src={arrowRight} alt="" className="size-8 px-1 py-[0.5419rem]" />
                        </Link>
                    </div>
                    <ul className="mt-12 grid gap-12 md:grid-cols-3 lg:mt-[4.167dvw] lg:flex lg:justify-between lg:gap-0">
                        {experts.map((e, i) => (
                            <li key={e.name} className="contents">
                                {i > 0 && (
                                    <img
                                        src={dividerVertical}
                                        alt=""
                                        aria-hidden
                                        className="mt-[2.969dvw] hidden h-[36.979dvw] w-0.5 shrink-0 lg:block"
                                    />
                                )}
                                <div className="flex flex-col items-center gap-[clamp(1.5rem,3.125dvw,3.75rem)] lg:w-[22.188dvw] lg:shrink-0 lg:pt-[4.323dvw]">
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

            <ClosingBand />
        </SiteLayout>
    );
}
