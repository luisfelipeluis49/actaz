import { Link } from '@inertiajs/react';

import { buttonClasses } from '../ui';
import { DEMO_HREF, DEMO_LABEL, HERO } from './content';
import { DeadlineCard, PublicationCard, SealedCaseCard } from './HeroCards';
import { Container } from './sections';

const IMAGE_BASE = '/images/marketing/hero-themis';

/** LCP image: responsive WebP with a JPEG fallback, high fetch priority, intrinsic size for CLS. */
function HeroPicture() {
    return (
        <picture className="forced-colors:hidden contrast-more:hidden">
            <source
                type="image/webp"
                srcSet={`${IMAGE_BASE}-800.webp 800w, ${IMAGE_BASE}-1440.webp 1440w`}
                sizes="(min-width: 1152px) 1152px, 100vw"
            />
            <img
                src={`${IMAGE_BASE}-1440.jpg`}
                width={1440}
                height={810}
                alt={HERO.imageAlt}
                fetchPriority="high"
                className="absolute inset-0 size-full object-cover object-[72%_center]"
            />
        </picture>
    );
}

function HeroCopy() {
    return (
        <div className="relative flex max-w-xl flex-col gap-6 text-primary-foreground">
            <p className="text-xs font-semibold tracking-[0.2em] text-gold-subtle uppercase">{HERO.eyebrow}</p>
            <h1 id="hero-title" className="font-serif text-5xl leading-[0.98] text-balance sm:text-6xl lg:text-7xl">
                {HERO.title}
            </h1>
            <p className="text-lg leading-relaxed text-primary-foreground/90">{HERO.lead}</p>
            <div className="flex flex-wrap gap-3">
                <Link href={DEMO_HREF} className={buttonClasses('secondary', 'lg', 'border-transparent')}>
                    {DEMO_LABEL}
                </Link>
                <Link
                    href="/seguranca"
                    className={buttonClasses(
                        'ghost',
                        'lg',
                        'border border-primary-foreground/50 text-primary-foreground hover:bg-primary-foreground/10',
                    )}
                >
                    Conhecer segurança
                </Link>
            </div>
        </div>
    );
}

/** Editorial hero: Themis backdrop behind a navy scrim, copy on the left, glass product cards. */
export default function Hero() {
    return (
        <section aria-labelledby="hero-title" className="pt-4">
            <Container>
                <div className="relative isolate overflow-hidden rounded-panel bg-primary shadow-elev-3">
                    <HeroPicture />
                    <div
                        aria-hidden="true"
                        className="absolute inset-0 bg-primary/80 forced-colors:hidden contrast-more:hidden lg:bg-transparent lg:bg-linear-to-r lg:from-primary lg:via-primary/85 lg:via-45% lg:to-primary/0"
                    />
                    <div className="relative grid gap-10 px-6 py-14 sm:px-10 lg:min-h-[40rem] lg:grid-cols-[1.15fr_1fr] lg:items-center lg:py-20">
                        <HeroCopy />
                        <div
                            aria-label="Exemplos da interface do ActaZ com dados fictícios"
                            role="group"
                            className="relative flex flex-col items-start gap-4 lg:items-end"
                        >
                            <PublicationCard className="lg:-translate-x-10" />
                            <DeadlineCard />
                            <SealedCaseCard className="lg:-translate-x-16" />
                        </div>
                    </div>
                </div>
            </Container>
        </section>
    );
}
