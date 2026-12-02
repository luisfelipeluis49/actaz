import { SiteHeader } from '../../layouts/SiteLayout';
import dividerTick from '../../../images/site/divider-821.svg';
import dividerVertical from '../../../images/site/divider-vertical-500.svg';
import innerHeroDivider from '../../../images/site/inner-hero-divider.svg';
import innerHero from '../../../images/site/inner-hero.png';
import scales from '../../../images/site/scales.png';
import tickSquare from '../../../images/site/tick-square.svg';
import valueEffortA from '../../../images/site/value-effort-a.svg';
import valueEffortB from '../../../images/site/value-effort-b.svg';
import valueEthics from '../../../images/site/value-ethics.svg';
import valueExcellenceA from '../../../images/site/value-excellence-a.svg';
import valueExcellenceB from '../../../images/site/value-excellence-b.svg';
import valueIntegrityA from '../../../images/site/value-integrity-a.svg';
import valueIntegrityB from '../../../images/site/value-integrity-b.svg';
import { heroLorem, type NavKey, teamIntro } from './content';
import { Button, Container, CroppedImage, cx, Line, type } from './ui';

/** Navy hero shared by the inner pages (Figma "Hero"). */
export function InnerHero({ title, current, text = heroLorem }: { title: string; current?: NavKey; text?: string }) {
    return (
        <section className="relative overflow-hidden rounded-b-[1rem] bg-navy pb-16 lg:min-h-[33.854dvw] lg:pt-[13.021dvw] lg:pb-[7.5dvw]">
            <img
                src={innerHero}
                alt=""
                aria-hidden
                className="pointer-events-none absolute top-0 left-0 size-full max-w-none -scale-x-100 object-cover object-[65%_center] lg:-left-[7.708dvw] lg:h-[62.448dvw] lg:w-[110.938dvw] lg:object-center"
            />
            <div className="absolute inset-0 bg-navy/85 backdrop-blur-[0.3125rem]" aria-hidden />
            <div className="lg:absolute lg:inset-x-0 lg:top-0">
                <SiteHeader current={current} />
            </div>
            <Container className="relative mt-[clamp(2.5rem,6dvw,4rem)] flex flex-col items-center gap-6 text-center text-white lg:mt-0 lg:flex-row lg:gap-[4.167dvw] lg:text-left">
                <h1 className={cx(type.display2, 'min-w-0 wrap-break-word lg:shrink-0')}>{title}</h1>
                <img
                    src={innerHeroDivider}
                    alt=""
                    aria-hidden
                    className="hidden h-[10.417dvw] w-0.5 shrink-0 lg:block"
                />
                <p
                    className={cx(
                        type.body,
                        'min-w-0 max-w-prose wrap-break-word lg:max-w-[40.156dvw] lg:leading-[1.28]',
                    )}
                >
                    {text}
                </p>
            </Container>
        </section>
    );
}

/** "Nossos Valores" – four pictograms separated by vertical rules. */
export function ValuesSection() {
    const values = [
        {
            label: 'Ética',
            icon: <img src={valueEthics} alt="" className="h-full w-auto -scale-y-100" />,
        },
        {
            label: 'Integridade',
            icon: (
                <div className="relative aspect-square h-full">
                    <img
                        src={valueIntegrityB}
                        alt=""
                        className="absolute top-0 left-0 h-[85.453%] w-full -scale-y-100"
                    />
                    <img
                        src={valueIntegrityA}
                        alt=""
                        className="absolute top-[21.46%] left-[38.82%] h-[78.535%] w-[22.288%] -scale-y-100"
                    />
                </div>
            ),
        },
        {
            label: 'Empenho',
            icon: (
                <div className="relative aspect-square h-full -scale-y-100">
                    <img src={valueEffortB} alt="" className="absolute inset-0 size-full" />
                    <img
                        src={valueEffortA}
                        alt=""
                        className="absolute top-[20.71%] left-[14.21%] h-[41.952%] w-[71.715%]"
                    />
                </div>
            ),
        },
        {
            label: 'Excelência',
            icon: (
                <div className="relative aspect-square h-full">
                    <img
                        src={valueExcellenceB}
                        alt=""
                        className="absolute top-0 left-0 h-[62.331%] w-full -scale-y-100"
                    />
                    <img
                        src={valueExcellenceA}
                        alt=""
                        className="absolute top-[10.121%] left-[31.19%] h-[89.879%] w-[37.611%] -scale-y-100"
                    />
                </div>
            ),
        },
    ];

    return (
        <section className="py-[clamp(3rem,8dvw,6rem)] lg:py-[8.333dvw]">
            <Container>
                <h2 className={cx(type.h1, 'text-center')}>Nossos Valores</h2>
                <ul className="mt-10 grid grid-cols-2 gap-x-4 gap-y-10 lg:mt-[4.167dvw] lg:flex lg:items-center lg:justify-between lg:gap-0">
                    {values.map((v, i) => (
                        <li key={v.label} className="contents">
                            {i > 0 && (
                                <img
                                    src={dividerVertical}
                                    alt=""
                                    aria-hidden
                                    className="hidden h-[26.042dvw] w-[0.09375rem] lg:block"
                                />
                            )}
                            <div className="flex min-w-0 flex-col items-center gap-[clamp(0.75rem,1.302dvw,1.5625rem)] text-center">
                                <div aria-hidden className="h-[clamp(4.25rem,8.333dvw,10rem)]">
                                    {v.icon}
                                </div>
                                <p className={cx(type.h4, 'max-w-full wrap-break-word')}>{v.label}</p>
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
                    className="mx-auto rounded-[1.25rem] lg:mx-0"
                />
                <div className="flex min-w-0 flex-col items-center text-center lg:items-start lg:pt-[3.125dvw] lg:text-left">
                    {/* Figma copy keeps the "exelência" spelling. */}
                    <h2 className={cx(type.h1, 'max-w-[24ch] wrap-break-word lg:max-w-[41.15dvw]')}>
                        +10 anos entregando exelência em serviços legais
                    </h2>
                    <Line
                        src={dividerTick}
                        className="mt-10 w-full max-w-[51.3125rem] lg:-ml-[0.833dvw] lg:mt-[3.906dvw] lg:w-[42.76dvw] lg:max-w-none"
                    />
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
        <section className="rounded-b-[1rem] bg-navy py-[clamp(3rem,7dvw,5rem)] text-center text-white lg:py-[5.365dvw]">
            <Container className="flex flex-col items-center gap-[clamp(2rem,4.167dvw,5rem)]">
                <div className="flex flex-col items-center gap-[clamp(1.5rem,2.604dvw,3.125rem)]">
                    <h2 className={type.h1}>soluções personalizadas para empresas</h2>
                    <p className={cx(type.body, 'max-w-prose lg:max-w-[55.313dvw] lg:leading-[1.28]')}>{teamIntro}</p>
                </div>
                <Button href="/contato" className="lg:px-[1.042dvw] lg:py-[max(0.5rem,0.521dvw)]">
                    Entre em Contato
                </Button>
            </Container>
        </section>
    );
}
