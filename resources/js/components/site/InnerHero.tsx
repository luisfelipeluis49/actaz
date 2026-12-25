import innerHeroDivider from '../../../images/site/inner-hero-divider.svg';
import innerHero from '../../../images/site/inner-hero.webp';
import { SiteHeader } from '../../layouts/SiteLayout';
import { type NavKey, usePublicSite } from './publicSite';
import { Container, cx, type } from './ui';

/** The photo belongs to the design of the demo firm. Other firms have the plain colour of their theme. */
function HeroPhoto() {
    return (
        <>
            <img
                src={innerHero}
                alt=""
                aria-hidden
                className="pointer-events-none absolute top-0 left-0 size-full max-w-none -scale-x-100 object-cover object-[65%_center] lg:-left-[7.708dvw] lg:h-[62.448dvw] lg:w-[110.938dvw] lg:object-center"
            />
            <div className="absolute inset-0 bg-navy/85 backdrop-blur-[0.3125rem]" aria-hidden />
        </>
    );
}

/** Navy hero shared by the inner pages (Figma "Hero"). */
export function InnerHero({ title, current, text }: { title: string; current?: NavKey; text: string }) {
    const { demo } = usePublicSite();
    return (
        <section
            className={cx(
                'relative overflow-hidden rounded-b-[1rem] bg-navy pb-16 lg:pb-[7.5dvw]',
                demo ? 'lg:min-h-[33.854dvw] lg:pt-[13.021dvw]' : 'lg:pt-[11rem]',
            )}
        >
            {demo && <HeroPhoto />}
            <div className="lg:absolute lg:inset-x-0 lg:top-0">
                <SiteHeader current={current} />
            </div>
            <Container className="relative mt-[clamp(2.5rem,6dvw,4rem)] flex flex-col items-center gap-6 text-center text-white lg:mt-0 lg:flex-row lg:gap-[4.167dvw] lg:text-left">
                <h1 className={cx(type.display2, 'min-w-0 wrap-break-word', demo && 'lg:shrink-0')}>{title}</h1>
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
