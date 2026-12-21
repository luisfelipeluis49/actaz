import { usePage } from '@inertiajs/react';

import { Wrap } from '../../components/marketing/blocks';
import ContactForm from '../../components/marketing/ContactForm';
import type { MarketingContactFlash, MarketingPageProps } from '../../components/marketing/types';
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
                <p className="m-0 rounded-2xl bg-[#e4f7c0] px-5 py-4 text-[#3f6212]">{flash.message}</p>
            )}
        </div>
    );
}

function HowItWorks({ loginUrl }: { loginUrl: string }) {
    return (
        <aside aria-labelledby="como-funciona" className="mk-dark h-fit rounded-3xl p-8">
            <h2 id="como-funciona" className="mk-h3 m-0 mb-5 text-3xl">
                Como funciona
            </h2>
            <ol className="m-0 flex list-none flex-col gap-4 p-0">
                {NEXT_STEPS.map((step, index) => (
                    <li key={step} className="flex gap-3.5">
                        <span aria-hidden="true" className="mk-h3 text-2xl leading-none text-(--mk-lime)">
                            {index + 1}
                        </span>
                        <span className="text-(--mk-muted-dark)">{step}</span>
                    </li>
                ))}
            </ol>
            <p className="m-0 mt-6 text-sm text-(--mk-muted-dark-2)">
                Este formulário é o canal comercial oficial. Já usa o ActaZ?{' '}
                <a href={loginUrl} className="underline">
                    Entre no sistema
                </a>
                .
            </p>
        </aside>
    );
}

/** /contato: demo request with explicit LGPD consent (#210). */
export default function Contato() {
    const { contactFlash, loginUrl } = usePage<MarketingPageProps>().props;
    return (
        <MarketingLayout>
            <section className="mk-dark pt-24 pb-20 lg:pb-32">
                <Wrap className="flex flex-col gap-6">
                    <h1 className="mk-h1 m-0 max-w-4xl">Solicite uma demonstração do ActaZ</h1>
                    <p className="m-0 max-w-xl text-[19px] text-(--mk-muted-dark)">
                        Conte um pouco sobre o seu escritório. Respondemos por e-mail para combinar uma apresentação com
                        dados fictícios.
                    </p>
                </Wrap>
            </section>
            <Wrap className="relative -mt-16 mb-24 grid gap-8 lg:grid-cols-[1.5fr_1fr]">
                <section
                    aria-labelledby="form-demo"
                    className="flex flex-col gap-6 rounded-3xl border border-(--mk-border) bg-white p-6 shadow-[0_30px_70px_rgb(10_46_38/0.16)] sm:p-10"
                >
                    <h2 id="form-demo" className="mk-h3 m-0 text-3xl">
                        Pedido de demonstração
                    </h2>
                    <ContactStatus flash={contactFlash} />
                    <ContactForm />
                </section>
                <HowItWorks loginUrl={loginUrl} />
            </Wrap>
        </MarketingLayout>
    );
}
