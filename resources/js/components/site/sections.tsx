import { SiteHeader } from '../../layouts/SiteLayout';
import dividerTick from '../../../images/site/divider-821.svg';
import dividerVertical from '../../../images/site/divider-vertical-500.svg';
import innerHeroDivider from '../../../images/site/inner-hero-divider.svg';
import innerHero from '../../../images/site/inner-hero.png';
import quote from '../../../images/site/quote.svg';
import scales from '../../../images/site/scales.png';
import starHalf from '../../../images/site/star-half.svg';
import star from '../../../images/site/star.svg';
import testimonialAvatar from '../../../images/site/testimonial-avatar.png';
import testimonialColumns from '../../../images/site/testimonial-columns.png';
import tickSquare from '../../../images/site/tick-square.svg';
import valueEffortA from '../../../images/site/value-effort-a.svg';
import valueEffortB from '../../../images/site/value-effort-b.svg';
import valueEthics from '../../../images/site/value-ethics.svg';
import valueExcellenceA from '../../../images/site/value-excellence-a.svg';
import valueExcellenceB from '../../../images/site/value-excellence-b.svg';
import valueIntegrityA from '../../../images/site/value-integrity-a.svg';
import valueIntegrityB from '../../../images/site/value-integrity-b.svg';
import { heroLorem, type NavKey, teamIntro } from './content';
import { Button, Container, CroppedImage, cx, Eyebrow, Line, type } from './ui';

/** 40.62rem navy hero used by every inner page (Figma "Hero"). */
export function InnerHero({ title, current, text = heroLorem }: { title: string; current: NavKey; text?: string }) {
    return (
        <section className="relative overflow-hidden rounded-b-[1rem] bg-navy pb-24 xl:h-[60.19dvh] xl:pb-0">
            <img
                src={innerHero}
                alt=""
                aria-hidden
                className="pointer-events-none absolute top-0 left-[-148px] h-[111dvh] w-[110.9dvw] max-w-none -scale-x-100 object-cover"
            />
            <div className="absolute inset-0 bg-navy/85 backdrop-blur-[0.3125rem]" aria-hidden />
            <SiteHeader current={current} />
            <Container className="relative mt-16 flex flex-col gap-8 text-white lg:flex-row lg:items-center lg:gap-20 xl:mt-[6.25dvw]">
                <h1 className={cx(type.display2, 'shrink-0')}>{title}</h1>
                <img
                    src={innerHeroDivider}
                    alt=""
                    aria-hidden
                    className="hidden h-[18.52dvh] w-0.5 lg:block"
                    style={{ objectFit: 'fill' }}
                />
                <p className={cx(type.body, 'max-w-[40.16dvw]')}>{text}</p>
            </Container>
        </section>
    );
}

/** "Nossos Valores" – four pictograms separated by vertical rules. */
export function ValuesSection() {
    const values = [
        {
            label: 'Ética',
            icon: <img src={valueEthics} alt="" className="h-[14.81dvh] w-[10.36dvw] -scale-y-100" />,
        },
        {
            label: 'Integridade',
            icon: (
                <div className="relative h-[14.81dvh] w-[8.333dvw]">
                    <img
                        src={valueIntegrityB}
                        alt=""
                        className="absolute top-0 left-0 h-[12.66dvh] w-[8.333dvw] -scale-y-100"
                    />
                    <img
                        src={valueIntegrityA}
                        alt=""
                        className="absolute top-[2.146rem] left-[3.882rem] h-[11.63dvh] w-[2.229rem] -scale-y-100"
                    />
                </div>
            ),
        },
        {
            label: 'Empenho',
            icon: (
                <div className="relative h-[14.81dvh] w-[8.333dvw] -scale-y-100">
                    <img src={valueEffortB} alt="" className="absolute inset-0 size-[8.333dvw]" />
                    <img
                        src={valueEffortA}
                        alt=""
                        className="absolute top-[2.071rem] left-[1.421rem] h-[6.215dvh] w-[5.976dvw]"
                    />
                </div>
            ),
        },
        {
            label: 'Excelência',
            icon: (
                <div className="relative h-[14.81dvh] w-[8.333dvw]">
                    <img
                        src={valueExcellenceB}
                        alt=""
                        className="absolute top-0 left-0 h-[9.234dvh] w-[8.333dvw] -scale-y-100"
                    />
                    <img
                        src={valueExcellenceA}
                        alt=""
                        className="absolute top-[1.012rem] left-[3.119rem] h-[13.32dvh] w-[3.761rem] -scale-y-100"
                    />
                </div>
            ),
        },
    ];

    return (
        <section className="py-24 xl:py-[8.333dvw]">
            <Container>
                <h2 className={cx(type.h1, 'text-center')}>Nossos Valores</h2>
                <ul className="mt-16 grid grid-cols-2 gap-y-16 xl:mt-[5.208dvw] xl:flex xl:items-center xl:justify-between">
                    {values.map((v, i) => (
                        <li key={v.label} className="contents">
                            {i > 0 && (
                                <img
                                    src={dividerVertical}
                                    alt=""
                                    aria-hidden
                                    className="hidden h-[46.3dvh] w-[0.09375rem] xl:block"
                                />
                            )}
                            <div className="flex flex-col items-center gap-[1.562rem]">
                                <div aria-hidden>{v.icon}</div>
                                <p className={type.h4}>{v.label}</p>
                            </div>
                        </li>
                    ))}
                </ul>
            </Container>
        </section>
    );
}

/** "+10 anos entregando excelência" with the scales photo and the four ticks. */
export function ExperienceSection() {
    const ticks = ['Experiência Sólida', 'Eficácia Comprovada', 'Atendimento Personalizado', 'Preços Transparentes'];

    return (
        <section className="py-20 xl:py-[5.208dvw]">
            <Container className="grid items-start gap-12 lg:grid-cols-[33.65dvw_1fr] xl:gap-[7.552dvw]">
                <CroppedImage
                    src={scales}
                    alt="Balança da justiça"
                    frame={[646, 804]}
                    crop={[54, 192, 700, 1050]}
                    className="rounded-[1.25rem]"
                />
                <div className="flex flex-col items-center text-center lg:items-start lg:pt-[3.75rem] lg:text-left">
                    {/* Figma copy keeps the "exelência" spelling. */}
                    <h2 className={cx(type.h1, 'max-w-[41.15dvw]')}>
                        +10 anos entregando exelência em serviços legais
                    </h2>
                    <Line src={dividerTick} className="mt-10 -ml-4 w-[42.76dvw] xl:mt-[3.906dvw]" />
                    <ul className="mt-10 flex flex-col gap-[1.875rem] xl:mt-[3.75rem]">
                        {ticks.map((t) => (
                            <li key={t} className="flex items-center gap-5">
                                <img src={tickSquare} alt="" className="size-8 p-[0.1669rem]" />
                                <span className={type.h5}>{t}</span>
                            </li>
                        ))}
                    </ul>
                </div>
            </Container>
        </section>
    );
}

/** Navy call-to-action band (Figma component "Pqq"). */
export function CtaBand() {
    return (
        <section className="rounded-b-[1rem] bg-navy py-20 text-center text-white xl:h-[49.35dvh] xl:py-[5.365dvw]">
            <Container className="flex flex-col items-center gap-12 xl:gap-20">
                <div className="flex flex-col items-center gap-[3.125rem]">
                    <h2 className={type.h1}>soluções personalizadas para empresas</h2>
                    <p className={cx(type.body, 'max-w-[55.31dvw]')}>{teamIntro}</p>
                </div>
                <Button href="/contato">Entre em Contato</Button>
            </Container>
        </section>
    );
}

/** Client testimonial (Figma component "Testimonial"). */
export function Testimonial() {
    return (
        <section className="py-20 xl:py-[5.208dvw]">
            <Container className="max-w-[79.79dvw]">
                <div className="grid items-start gap-10 lg:grid-cols-[minmax(0,24.74dvw)_1fr]">
                    <div className="flex flex-col items-center gap-5 text-center lg:relative lg:z-10 lg:w-[40.94dvw] lg:items-start lg:pt-[3.802dvw] lg:text-left">
                        <Eyebrow>Depoimento</Eyebrow>
                        <h2 className={cx(type.h1, 'lg:max-w-[29.17dvw] xl:max-w-none')}>
                            Veja o que nossos clientes tem a dizer
                        </h2>
                    </div>
                    <CroppedImage
                        src={testimonialColumns}
                        alt=""
                        frame={[1057, 340]}
                        crop={[0, 0, 1122, 340]}
                        flip
                        className="hidden lg:block"
                    />
                </div>

                <figure className="mt-16 grid items-start gap-10 md:grid-cols-[15.62dvw_1fr] lg:mt-[7.552dvw] lg:gap-[13.96dvw]">
                    <CroppedImage
                        src={testimonialAvatar}
                        alt="Foto de Marcos B."
                        frame={[300, 300]}
                        crop={[228, 18, 845, 563]}
                        className="mx-auto max-w-[15.62dvw] rounded-full md:mx-0"
                    />
                    <div className="relative">
                        <img
                            src={quote}
                            alt=""
                            aria-hidden
                            className="absolute -top-[0.9375rem] -left-[2.562rem] h-[15.93dvh] w-[12.03dvw]"
                        />
                        <blockquote className={cx(type.body, 'relative max-w-[48.49dvw] pt-[4.844dvw]')}>
                            Procurava um escritório que realmente entendesse do nosso negócio, e na Gammaro &amp;
                            Gonçalves encontrei parceiros estratégicos. A equipe não mede esforços para criar soluções
                            personalizadas, sempre com um atendimento ágil e transparente. A visão de negócios deles é
                            um diferencial que nos trouxe resultados concretos e muita segurança jurídica. O uso da
                            tecnologia para acesso aos processos é fantástico. Recomendo fortemente a todos que buscam
                            excelência e comprometimento.
                        </blockquote>
                        <figcaption className="relative mt-10 flex flex-wrap items-center gap-5">
                            <span className={type.h6}>Marcos B -</span>
                            <span className="flex gap-2.5" aria-label="Avaliação 4.8 de 5">
                                {[star, star, star, star, starHalf].map((s, i) => (
                                    <img key={i} src={s} alt="" className="size-6 px-[0.125rem] py-[0.1562rem]" />
                                ))}
                            </span>
                            <span>
                                <span className={type.h6}>4.8/5 - </span>
                                <span className={type.body}>322 Análises</span>
                            </span>
                        </figcaption>
                    </div>
                </figure>
            </Container>
        </section>
    );
}
