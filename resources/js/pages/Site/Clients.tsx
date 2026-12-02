import type { ReactNode } from 'react';

import { CtaBand, ExperienceSection, InnerHero, Testimonial } from '../../components/site/sections';
import { Container, cx, type } from '../../components/site/ui';
import government from '../../../images/site/client-government.svg';
import g18 from '../../../images/site/client-hullianz-g18.svg';
import g22 from '../../../images/site/client-hullianz-g22.svg';
import g26 from '../../../images/site/client-hullianz-g26.svg';
import g30 from '../../../images/site/client-hullianz-g30.svg';
import g34 from '../../../images/site/client-hullianz-g34.svg';
import g38 from '../../../images/site/client-hullianz-g38.svg';
import g42 from '../../../images/site/client-hullianz-g42.svg';
import g46 from '../../../images/site/client-hullianz-g46.svg';
import inclover from '../../../images/site/client-inclover.svg';
import dividerVertical from '../../../images/site/divider-vertical-340.svg';
import iconLocation from '../../../images/site/icon-location-dark.svg';
import SiteLayout from '../../layouts/SiteLayout';

// Client entries and copy are placeholders in the Figma file; kept verbatim.
const lorem = [
    'Lorem ipsum dolor sit amet consectetur. Commodo pulvinar molestie pellentesque urna libero velit porta. Velit pellentesque hac gravida pellentesque est semper. Duis lectus gravida ultricies eleifend in pharetra faucibus orci sem. .',
    'Cum mattis mollis odio gravida adipiscing. Facilisis scelerisque non lacinia tincidunt faucibus tortor vel. Erat risus etiam quam pretium ornare. Semper orci arcu pulvinar adipiscing pretium. Erat facilisis dis arcu senectus sit mi fermentum eu aliquam. Felis neque posuere pharetra porttitor lacinia proin pretium.',
];

const hullianzParts: [string, number, number, number, number][] = [
    [g30, 0, 0, 100, 83.331],
    [g34, 58.33, 4.1, 41.667, 66.676],
    [g38, 0, 4.1, 41.667, 66.676],
    [g18, 58.33, 19.66, 27.779, 43.792],
    [g22, 13.89, 19.66, 27.779, 43.792],
    [g46, 41.67, 46.42, 16.666, 18.614],
    [g26, 25.04, 77.14, 49.926, 19.14],
    [g42, 11.26, 84.4, 77.473, 27.153],
];

const clients: { name: string; logo: ReactNode }[] = [
    {
        name: 'Empresa XPTO LTDA',
        logo: (
            <div className="flex size-[11.46dvw] items-center justify-center bg-navy">
                <img src={government} alt="" className="h-[11.57dvh] w-[5.208dvw]" />
            </div>
        ),
    },
    {
        name: 'Comidas Saudáveis S/A',
        logo: (
            <div className="flex size-[11.46dvw] items-center justify-center bg-navy">
                <div className="relative h-[10.33dvh] w-[5.208dvw] -scale-y-100">
                    {hullianzParts.map(([src, x, y, w, h]) => (
                        <img
                            key={src}
                            src={src}
                            alt=""
                            className="absolute"
                            style={{ left: x, top: y, width: w, height: h }}
                        />
                    ))}
                </div>
            </div>
        ),
    },
    { name: 'Inclover HDDs LTDA', logo: <img src={inclover} alt="" className="size-[11.46dvw]" /> },
];

export default function Clients() {
    return (
        <SiteLayout title="Clientes" description="Empresas que confiam na Gammaro & Gonçalves.">
            <InnerHero title="Clientes" current="clientes" />

            <section className="py-20 xl:pt-[9.375dvw]">
                <Container className="max-w-[66.46dvw]">
                    <h2 className={cx(type.h1, 'text-center text-ink-strong')}>We are Reached International Client</h2>
                    <ul className="mt-16 flex flex-col gap-24 xl:mt-[6.25dvw] xl:gap-[9.844dvw]">
                        {clients.map((c, i) => {
                            const reversed = i % 2 === 1;
                            return (
                                <li
                                    key={c.name}
                                    className={cx(
                                        'flex flex-col items-center gap-10 lg:flex-row lg:gap-[6.771dvw]',
                                        reversed && 'lg:flex-row-reverse',
                                    )}
                                >
                                    <div className="shrink-0" aria-hidden>
                                        {c.logo}
                                    </div>
                                    <img
                                        src={dividerVertical}
                                        alt=""
                                        aria-hidden
                                        className="hidden h-[31.48dvh] w-px lg:block"
                                    />
                                    <div className="flex flex-col gap-[1.875rem]">
                                        <h3 className={cx(type.h4, 'text-ink-strong')}>{c.name}</h3>
                                        <p className="flex items-center gap-[0.9375rem]">
                                            <img
                                                src={iconLocation}
                                                alt=""
                                                className="size-11 px-[0.4rem] py-[0.2294rem]"
                                            />
                                            <span className={cx(type.h6, 'text-ink-strong')}>
                                                +79 Mechanic Rd.Miami, FL 33125
                                            </span>
                                        </p>
                                        <div className={cx(type.body, 'flex max-w-[41.46dvw] flex-col gap-[1.3em]')}>
                                            {lorem.map((p) => (
                                                <p key={p.slice(0, 16)}>{p}</p>
                                            ))}
                                        </div>
                                    </div>
                                </li>
                            );
                        })}
                    </ul>
                </Container>
            </section>

            <ExperienceSection />
            <CtaBand />
            <Testimonial />
        </SiteLayout>
    );
}
