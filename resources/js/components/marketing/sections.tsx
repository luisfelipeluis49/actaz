import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { buttonClasses, cn } from '../ui';
import { CTA_BAND, DEMO_HREF, DEMO_LABEL } from './content';
import type { FaqItem } from './types';

/** Centered page column with the site's horizontal gutters. */
export function Container({ className, children }: { className?: string; children: ReactNode }) {
    return <div className={cn('mx-auto w-full max-w-6xl px-4 sm:px-6', className)}>{children}</div>;
}

export function Eyebrow({ className, children }: { className?: string; children: ReactNode }) {
    return <p className={cn('text-xs font-semibold tracking-[0.18em] text-accent uppercase', className)}>{children}</p>;
}

type HeadingProps = { id: string; eyebrow: string; title: string; lead?: string; className?: string };

/** Section `<h2>` in the editorial serif (Instrument Serif ships one weight: never bold). */
export function SectionHeading({ id, eyebrow, title, lead, className }: HeadingProps) {
    return (
        <div className={cn('flex max-w-3xl flex-col gap-3', className)}>
            <Eyebrow>{eyebrow}</Eyebrow>
            <h2 id={id} className="font-serif text-4xl leading-[1.05] text-balance text-foreground sm:text-5xl">
                {title}
            </h2>
            {lead && <p className="text-lg leading-relaxed text-foreground-muted">{lead}</p>}
        </div>
    );
}

/** Inner-page introduction with the page `<h1>`. */
export function PageIntro({ eyebrow, title, lead }: { eyebrow: string; title: string; lead: string }) {
    return (
        <Container className="pt-16 pb-10 sm:pt-24">
            <div className="flex max-w-3xl flex-col gap-4">
                <Eyebrow>{eyebrow}</Eyebrow>
                <h1 className="font-serif text-5xl leading-[1.02] text-balance text-foreground sm:text-6xl">{title}</h1>
                <p className="text-lg leading-relaxed text-foreground-muted sm:text-xl">{lead}</p>
            </div>
        </Container>
    );
}

/** Accessible FAQ with native disclosure widgets; the same items feed the FAQPage JSON-LD. */
export function FaqList({ items }: { items: FaqItem[] }) {
    return (
        <div
            data-surface="solid"
            className="divide-y divide-border rounded-card border border-border bg-surface shadow-elev-1"
        >
            {items.map((item) => (
                <details key={item.question} className="group px-5 py-4 sm:px-6">
                    <summary className="ax-focus-ring flex cursor-pointer list-none items-start justify-between gap-4 rounded-control font-medium text-foreground [&::-webkit-details-marker]:hidden">
                        <span>{item.question}</span>
                        <span
                            aria-hidden="true"
                            className="mt-0.5 font-serif text-xl leading-none text-accent group-open:rotate-45 ax-motion transition-transform"
                        >
                            +
                        </span>
                    </summary>
                    <p className="mt-3 max-w-3xl leading-relaxed text-foreground-muted">{item.answer}</p>
                </details>
            ))}
        </div>
    );
}

export function FaqSection({ items, title = 'Perguntas frequentes' }: { items: FaqItem[]; title?: string }) {
    return (
        <section aria-labelledby="faq" className="py-20">
            <Container className="grid gap-10 lg:grid-cols-[1fr_1.6fr]">
                <SectionHeading id="faq" eyebrow="FAQ" title={title} />
                <FaqList items={items} />
            </Container>
        </section>
    );
}

/** Closing demo call to action on a solid navy band. */
export function CtaBand() {
    return (
        <section aria-labelledby="cta-demo" className="pb-20">
            <Container>
                <div className="flex flex-col items-start gap-6 rounded-panel bg-primary px-6 py-12 text-primary-foreground shadow-elev-3 sm:px-12 lg:flex-row lg:items-center lg:justify-between">
                    <div className="flex max-w-2xl flex-col gap-3">
                        <h2 id="cta-demo" className="font-serif text-4xl leading-tight text-balance">
                            {CTA_BAND.title}
                        </h2>
                        <p className="leading-relaxed text-primary-foreground/85">{CTA_BAND.text}</p>
                    </div>
                    <Link href={DEMO_HREF} className={buttonClasses('secondary', 'lg', 'border-transparent')}>
                        {DEMO_LABEL}
                    </Link>
                </div>
            </Container>
        </section>
    );
}
