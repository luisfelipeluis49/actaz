import { Link } from '@inertiajs/react';

import { areaHref, practiceAreas } from '../../components/site/content';
import { CtaBand, ExperienceSection, InnerHero, Testimonial } from '../../components/site/sections';
import { Container, CroppedImage, cx, Line, type } from '../../components/site/ui';
import arrowRight from '../../../images/site/arrow-right-dark.svg';
import divider727 from '../../../images/site/divider-727.svg';
import gavel from '../../../images/site/practice-gavel.png';
import SiteLayout from '../../layouts/SiteLayout';

function AreaList({ areas }: { areas: readonly { slug: string; title: string }[] }) {
    return (
        <ul className="flex flex-col gap-[2.125rem]">
            {areas.map((a, i) => (
                <li key={a.slug} className="flex flex-col gap-[2.125rem]">
                    {i > 0 && <Line src={divider727} className="w-full" />}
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
    );
}

export default function PracticeAreas() {
    return (
        <SiteLayout
            title="Áreas de Atuação"
            description="Direito Empresarial, do Trabalho, Tributário, Societário, Recuperação Judicial e Falência, Consumidor, Imobiliário e Administrativo."
        >
            <InnerHero title="Áreas de Atuação" current="atuacao" />

            <section className="pt-20 xl:pt-[9.375dvw]">
                <Container>
                    <div className="grid items-end gap-10 lg:grid-cols-[minmax(0,56.25dvw)_1fr]">
                        <CroppedImage
                            src={gavel}
                            alt="Martelo de juiz"
                            frame={[1080, 402]}
                            crop={[22, 207, 1102, 726]}
                            flip
                            className="rounded-[1rem]"
                        />
                        <h2
                            className={cx(
                                type.h1,
                                'text-center lg:relative lg:z-10 lg:-ml-[12dvw] lg:max-w-[41.15dvw] lg:text-left',
                            )}
                        >
                            Serviços profissionais a disposição da sua empresa
                        </h2>
                    </div>
                    <div className="mt-16 grid gap-[2.125rem] md:grid-cols-2 md:gap-[7.396dvw] xl:mt-[12.55dvw]">
                        <AreaList areas={practiceAreas.slice(0, 4)} />
                        <AreaList areas={practiceAreas.slice(4)} />
                    </div>
                </Container>
            </section>

            <div className="xl:pt-[4.167dvw]">
                <ExperienceSection />
            </div>
            <CtaBand />
            <Testimonial />
        </SiteLayout>
    );
}
