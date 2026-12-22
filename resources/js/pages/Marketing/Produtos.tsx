import { DemoButton, Icon, SectionIntro, Wrap } from '../../components/marketing/blocks';
import { CONNECTORS, MODULES } from '../../components/marketing/produtos-data';
import ProductScreen from '../../components/marketing/ProductScreen';
import ProductSection from '../../components/marketing/ProductSection';
import MarketingLayout from '../../layouts/MarketingLayout';

function ProductsHero() {
    return (
        <section className="mk-hero-library py-20 lg:py-36 text-(--mk-salvia)">
            <Wrap className="flex flex-col gap-14">
                <div className="flex flex-wrap items-end gap-x-20 gap-y-8">
                    <h1 className="mk-h1 m-0 flex-[1_1_640px]">Um sistema para o Jurídico, o CRM e o Administrativo</h1>
                    <p className="m-0 flex-[1_1_340px] text-[19px] text-(--mk-muted-dark)">
                        Cada módulo usa os mesmos processos, clientes e documentos. O que entra pelo atendimento chega
                        ao contencioso e ao financeiro sem retrabalho.
                    </p>
                </div>
                <nav aria-label="Produtos nesta página">
                    <ul className="m-0 grid list-none grid-cols-[repeat(auto-fit,minmax(160px,1fr))] border-t border-(--mk-rule-dark) p-0">
                        {MODULES.map((item) => (
                            <li key={item.id} className="border-b border-(--mk-rule-dark)">
                                <a
                                    href={`#${item.id}`}
                                    className="flex flex-col gap-3.5 py-5.5 pr-4 text-lg font-medium text-(--mk-salvia) no-underline hover:text-(--mk-lime)"
                                >
                                    <Icon d={item.icon} size={26} className="text-(--mk-lime)" />
                                    {item.label}
                                </a>
                            </li>
                        ))}
                    </ul>
                </nav>
            </Wrap>
        </section>
    );
}

function SigningBand() {
    return (
        <section
            aria-label="Do contato ao contrato"
            className="mk-band-signing mk-photo py-24 lg:py-40 text-(--mk-salvia)"
        >
            <Wrap className="flex flex-col items-start gap-5">
                <p className="mk-h m-0 max-w-3xl text-[clamp(34px,4vw,54px)] leading-[1.08]">
                    Do primeiro contato ao contrato assinado, no mesmo sistema e com o mesmo cuidado.
                </p>
                <DemoButton />
            </Wrap>
        </section>
    );
}

function Connectors() {
    return (
        <section id="integracoes" aria-labelledby="integracoes-titulo" className="mk-dark scroll-mt-4 py-20 lg:py-32">
            <Wrap className="flex flex-col gap-14">
                <SectionIntro
                    id="integracoes-titulo"
                    dark
                    title="Integrado aos serviços que o escritório já usa"
                    lead="Conexões ativadas pela administração do escritório, com credenciais guardadas criptografadas."
                />
                <ul className="m-0 grid list-none grid-cols-[repeat(auto-fit,minmax(min(300px,100%),1fr))] gap-px overflow-hidden rounded-[20px] border border-(--mk-rule-dark) bg-(--mk-rule-dark) p-0">
                    {CONNECTORS.map((connector) => (
                        <li key={connector.t} className="flex min-h-[170px] flex-col gap-2.5 bg-(--mk-noite) p-7.5">
                            <Icon d={connector.icon} size={28} className="text-(--mk-lime)" />
                            <strong className="text-[19px] font-semibold">{connector.t}</strong>
                            <span className="text-[15px] text-(--mk-muted-dark-2)">{connector.d}</span>
                        </li>
                    ))}
                </ul>
                <p className="m-0 max-w-2xl text-(--mk-muted-dark)">
                    Para os seus próprios sistemas há API com permissões por token, webhooks assinados e um servidor MCP
                    somente de leitura.
                </p>
                <ProductScreen id="integracoes" />
            </Wrap>
        </section>
    );
}

function DemoInvite() {
    return (
        <section aria-labelledby="produtos-demo" className="py-20 lg:py-32">
            <Wrap className="flex flex-wrap items-center gap-x-20 gap-y-8">
                <h2 id="produtos-demo" className="mk-h mk-h2 m-0 flex-[1_1_560px]">
                    Veja os módulos funcionando com dados fictícios
                </h2>
                <div className="flex flex-[1_1_300px] flex-col items-start gap-5">
                    <p className="m-0 text-(--mk-muted)">
                        Uma apresentação guiada, montada para o perfil do seu escritório.
                    </p>
                    <DemoButton kind="floresta" />
                </div>
            </Wrap>
        </section>
    );
}

/** /produtos: seven modules with alternating product screens, connectors and a demo invitation. */
export default function Produtos() {
    return (
        <MarketingLayout>
            <ProductsHero />
            {MODULES.map((item, index) => (
                <ProductSection key={item.id} item={item} index={index} />
            ))}
            <SigningBand />
            <Connectors />
            <DemoInvite />
        </MarketingLayout>
    );
}
