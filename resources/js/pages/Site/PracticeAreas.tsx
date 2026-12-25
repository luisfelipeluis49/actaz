import { Link } from '@inertiajs/react';

import { ClosingBand } from '../../components/site/ClosingBand';
import { demoHeroText } from '../../components/site/demo/content';
import { InnerHero } from '../../components/site/InnerHero';
import { areaHref, usePublicSite } from '../../components/site/publicSite';
import { ExperienceSection } from '../../components/site/sections';
import { Container, CroppedImage, cx, Line, type } from '../../components/site/ui';
import arrowRight from '../../../images/site/arrow-right-dark.svg';
import divider727 from '../../../images/site/divider-727.svg';
import gavel from '../../../images/site/practice-gavel.webp';
import SiteLayout from '../../layouts/SiteLayout';

function AreaList({ areas }: { areas: readonly { slug: string; title: string }[] }) {
    return (
        <ul className="flex flex-col gap-[2.125rem]">
            {areas.map((a, i) => (
                <li key={a.slug} className="flex flex-col gap-[2.125rem]">
                    {i > 0 && <Line src={divider727} className="w-full" />}
                    <Link href={areaHref(a.slug)} className="group flex items-center gap-[4.479dvw]">
                        <span className={cx(type.h5, 'flex-1 group-hover:underline group-hover:underline-offset-4')}>
                            {a.title}
                        </span>
                        <img
                            src={arrowRight}
                            alt=""
                            className="size-12 px-1.5 py-[0.8125rem] transition-transform group-hover:translate-x-1"
                        />
                    </Link>
                </li>
            ))}
        </ul>
    );
}

/** The list of areas, designed for the demo firm. */
export default function PracticeAreas() {
    const { practice_areas: practiceAreas } = usePublicSite();
    return (
        <SiteLayout
            title="Áreas de Atuação"
            description="Direito Empresarial, do Trabalho, Tributário, Societário, Recuperação Judicial e Falência, Consumidor, Imobiliário e Administrativo."
        >
            <InnerHero title="Áreas de Atuação" current="atuacao" text={demoHeroText.atuacao} />

            <section className="pt-[clamp(3rem,8dvw,5rem)] lg:pt-[9.375dvw]">
                <Container>
                    <div className="grid items-start lg:grid-cols-[minmax(0,56.25dvw)_minmax(0,1fr)]">
                        <CroppedImage
                            src={gavel}
                            alt="Martelo de juiz"
                            frame={[1080, 402]}
                            crop={[22, 207, 1102, 726]}
                            flip
                            className="rounded-[clamp(1rem,2.083dvw,2.5rem)]"
                        />
                        <h2
                            className={cx(
                                type.h1,
                                'relative mt-6 text-center text-ink lg:mt-[12.813dvw] lg:-ml-[14.271dvw] lg:max-w-[41.146dvw] lg:text-left',
                            )}
                        >
                            Serviços profissionais a disposição da sua empresa
                        </h2>
                    </div>
                    <div className="mt-[clamp(2.5rem,6dvw,4rem)] grid gap-[2.125rem] md:grid-cols-2 md:gap-[7.396dvw] lg:mt-[5.208dvw]">
                        <AreaList areas={practiceAreas.slice(0, 4)} />
                        <AreaList areas={practiceAreas.slice(4)} />
                    </div>
                </Container>
            </section>

            <div className="xl:pt-[4.167dvw]">
                <ExperienceSection />
            </div>
            <ClosingBand />
        </SiteLayout>
    );
}
