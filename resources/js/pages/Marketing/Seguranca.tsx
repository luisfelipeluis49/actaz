import { SECURITY_INTRO, SECURITY_SECTIONS, type SecuritySection } from '../../components/marketing/security';
import { Container, CtaBand, Eyebrow, PageIntro } from '../../components/marketing/sections';
import MarketingLayout from '../../layouts/MarketingLayout';

function SectionBlock({ section }: { section: SecuritySection }) {
    return (
        <section
            aria-labelledby={section.id}
            data-surface="solid"
            className="grid gap-6 rounded-card border border-border bg-surface p-6 shadow-elev-1 sm:p-10 lg:grid-cols-[1fr_1.3fr]"
        >
            <div className="flex flex-col gap-3">
                <Eyebrow>{section.eyebrow}</Eyebrow>
                <h2
                    id={section.id}
                    className="font-serif text-3xl leading-tight text-balance text-foreground sm:text-4xl"
                >
                    {section.title}
                </h2>
                {section.paragraphs.map((paragraph) => (
                    <p key={paragraph} className="leading-relaxed text-foreground-muted">
                        {paragraph}
                    </p>
                ))}
            </div>
            <ul className="flex flex-col gap-3">
                {section.points.map((point) => (
                    <li key={point} className="border-l-2 border-accent pl-4 leading-relaxed text-foreground">
                        {point}
                    </li>
                ))}
            </ul>
        </section>
    );
}

/** /seguranca: multi-tenant isolation, sealed cases, deterministic deadlines, LGPD and audit (#210). */
export default function Seguranca() {
    return (
        <MarketingLayout>
            <PageIntro {...SECURITY_INTRO} />
            <Container className="flex flex-col gap-6 pb-20">
                {SECURITY_SECTIONS.map((section) => (
                    <SectionBlock key={section.id} section={section} />
                ))}
            </Container>
            <CtaBand />
        </MarketingLayout>
    );
}
