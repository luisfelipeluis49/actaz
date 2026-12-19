import { Link } from '@inertiajs/react';

import { buttonClasses } from '../ui';
import { PILLARS, SECURITY_BAND } from './content';
import { Container } from './sections';

/** Architecture pillars in place of a logo strip: no customer logos or seals we do not have. */
export function TrustStrip() {
    return (
        <section aria-labelledby="pilares" className="pt-16 pb-4">
            <Container>
                <h2 id="pilares" className="sr-only">
                    Pilares da arquitetura
                </h2>
                <ul className="grid gap-px overflow-hidden rounded-card border border-border bg-border sm:grid-cols-2 lg:grid-cols-4">
                    {PILLARS.map((pillar) => (
                        <li key={pillar.title} className="flex flex-col gap-2 bg-surface p-6">
                            <p className="text-xs font-semibold tracking-[0.16em] text-accent uppercase">
                                {pillar.reference}
                            </p>
                            <h3 className="font-serif text-2xl leading-tight text-foreground">{pillar.title}</h3>
                            <p className="text-sm leading-relaxed text-foreground-muted">{pillar.text}</p>
                        </li>
                    ))}
                </ul>
            </Container>
        </section>
    );
}

/** Solid band (legal text is never on glass) summarising the security guarantees. */
export function SecurityBand() {
    return (
        <section aria-labelledby="seguranca-destaque" className="py-20">
            <Container>
                <div className="grid gap-10 rounded-panel border border-border bg-surface p-8 shadow-elev-1 sm:p-12 lg:grid-cols-[1fr_1.1fr]">
                    <div className="flex flex-col gap-4">
                        <p className="text-xs font-semibold tracking-[0.18em] text-accent uppercase">
                            Segurança, LGPD e sigilo
                        </p>
                        <h2
                            id="seguranca-destaque"
                            className="font-serif text-4xl leading-[1.05] text-balance text-foreground"
                        >
                            {SECURITY_BAND.title}
                        </h2>
                        <p className="leading-relaxed text-foreground-muted">{SECURITY_BAND.lead}</p>
                        <Link href="/seguranca" className={buttonClasses('primary', 'md', 'w-fit')}>
                            Ver como protegemos os dados
                        </Link>
                    </div>
                    <ul className="flex flex-col divide-y divide-border">
                        {SECURITY_BAND.points.map((point) => (
                            <li key={point} className="flex gap-4 py-4 first:pt-0 last:pb-0">
                                <span aria-hidden="true" className="mt-2 size-1.5 shrink-0 rounded-full bg-accent" />
                                <p className="leading-relaxed text-foreground">{point}</p>
                            </li>
                        ))}
                    </ul>
                </div>
            </Container>
        </section>
    );
}
