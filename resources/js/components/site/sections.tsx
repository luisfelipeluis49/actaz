// Sections of the pages designed for the demo firm: they hold its claims, so no other page may import them (ADR 0091).
import dividerTick from '../../../images/site/divider-821.svg';
import dividerVertical from '../../../images/site/divider-vertical-500.svg';
import scales from '../../../images/site/scales.webp';
import tickSquare from '../../../images/site/tick-square.svg';
import valueEffortA from '../../../images/site/value-effort-a.svg';
import valueEffortB from '../../../images/site/value-effort-b.svg';
import valueEthics from '../../../images/site/value-ethics.svg';
import valueExcellenceA from '../../../images/site/value-excellence-a.svg';
import valueExcellenceB from '../../../images/site/value-excellence-b.svg';
import valueIntegrityA from '../../../images/site/value-integrity-a.svg';
import valueIntegrityB from '../../../images/site/value-integrity-b.svg';
import { Container, CroppedImage, cx, Line, type } from './ui';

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
