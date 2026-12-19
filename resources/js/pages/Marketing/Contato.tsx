import { usePage } from '@inertiajs/react';

import ContactForm from '../../components/marketing/ContactForm';
import { Container, Eyebrow, PageIntro } from '../../components/marketing/sections';
import type { MarketingContactFlash, MarketingPageProps } from '../../components/marketing/types';
import { Card, CardContent, CardHeader, CardTitle } from '../../components/ui';
import MarketingLayout from '../../layouts/MarketingLayout';

const NEXT_STEPS = [
    'Nossa equipe lê o seu pedido e responde pelo e-mail informado.',
    'Combinamos uma apresentação online com dados fictícios.',
    'Você recebe uma proposta sob consulta, sem compromisso de contratação.',
];

/** Always-mounted live region, so the confirmation is announced when it arrives. */
function ContactStatus({ flash }: { flash?: MarketingContactFlash }) {
    return (
        <div role="status" aria-live="polite">
            {flash?.status === 'sent' && (
                <p className="rounded-card border border-success bg-success-subtle px-5 py-4 text-success-emphasis">
                    {flash.message}
                </p>
            )}
        </div>
    );
}

function ChannelsCard({ loginUrl }: { loginUrl: string }) {
    return (
        <Card as="section" aria-labelledby="canais" className="h-fit">
            <CardHeader>
                <Eyebrow>Canais</Eyebrow>
                <CardTitle as="h2" id="canais">
                    Como funciona
                </CardTitle>
            </CardHeader>
            <CardContent className="flex flex-col gap-5 text-sm leading-relaxed text-foreground">
                <ol className="flex flex-col gap-3">
                    {NEXT_STEPS.map((step, index) => (
                        <li key={step} className="flex gap-3">
                            <span aria-hidden="true" className="font-serif text-xl leading-none text-accent">
                                {index + 1}
                            </span>
                            <span>{step}</span>
                        </li>
                    ))}
                </ol>
                <p className="text-foreground-muted">
                    Este formulário é o canal comercial oficial. Já usa o ActaZ?{' '}
                    <a
                        href={loginUrl}
                        className="ax-focus-ring rounded-control font-medium text-foreground underline underline-offset-4"
                    >
                        Entre no sistema
                    </a>
                    .
                </p>
            </CardContent>
        </Card>
    );
}

/** /contato: demo request with explicit LGPD consent (#210). */
export default function Contato() {
    const { contactFlash, loginUrl } = usePage<MarketingPageProps>().props;
    return (
        <MarketingLayout>
            <PageIntro
                eyebrow="Demonstração"
                title="Solicite uma demonstração do ActaZ"
                lead="Conte um pouco sobre o seu escritório. Respondemos por e-mail para combinar uma apresentação com dados fictícios."
            />
            <Container className="grid gap-8 pb-20 lg:grid-cols-[1.5fr_1fr]">
                <section
                    aria-labelledby="form-demo"
                    data-surface="solid"
                    className="flex flex-col gap-6 rounded-card border border-border bg-surface p-6 shadow-elev-1 sm:p-10"
                >
                    <h2 id="form-demo" className="font-serif text-3xl text-foreground">
                        Pedido de demonstração
                    </h2>
                    <ContactStatus flash={contactFlash} />
                    <ContactForm />
                </section>
                <ChannelsCard loginUrl={loginUrl} />
            </Container>
        </MarketingLayout>
    );
}
