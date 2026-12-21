import { LinkButton, Wrap } from '../../components/marketing/blocks';
import MarketingLayout from '../../layouts/MarketingLayout';

const PROGRAM = [
    {
        title: 'Implantação acompanhada',
        text: 'Importação de processos e clientes, configuração dos perfis de acesso e do calendário de cada tribunal com a nossa equipe.',
    },
    {
        title: 'Canal direto com o produto',
        text: 'Os pedidos dos escritórios fundadores entram no planejamento junto com as pessoas que constroem o sistema.',
    },
];

function ClientsHero() {
    return (
        <section className="mk-hero-sp py-24 lg:py-40 text-(--mk-salvia)">
            <Wrap className="flex flex-wrap items-end gap-x-20 gap-y-12">
                <h1 className="mk-h1 m-0 flex-[1_1_640px]">Escritórios fundadores</h1>
                <p className="m-0 flex-[1_1_340px] text-[19px] text-(--mk-muted-dark)">
                    O ActaZ está entrando em produção com um grupo pequeno de escritórios. Quem chega agora implanta com
                    acompanhamento próximo e ajuda a decidir o que vem a seguir.
                </p>
            </Wrap>
        </section>
    );
}

function Program() {
    return (
        <section aria-label="Programa de escritórios fundadores" className="py-20 lg:py-30">
            <Wrap className="grid grid-cols-[repeat(auto-fit,minmax(min(280px,100%),1fr))] border-t-2 border-(--mk-noite)">
                {PROGRAM.map((item) => (
                    <div key={item.title} className="flex flex-col gap-3 pt-8 pr-8">
                        <h2 className="mk-h3 m-0 text-[34px] leading-[1.1]">{item.title}</h2>
                        <p className="m-0 text-(--mk-muted)">{item.text}</p>
                    </div>
                ))}
            </Wrap>
        </section>
    );
}

function Stories() {
    return (
        <section aria-labelledby="historias" className="pb-20 lg:pb-30">
            <Wrap>
                <div className="flex flex-wrap overflow-hidden rounded-[28px] bg-(--mk-surface)">
                    <div
                        role="img"
                        aria-label="Dois profissionais comemorando no escritório"
                        className="mk-photo-highfive min-h-[420px] flex-[1_1_460px]"
                    />
                    <div className="flex flex-[1_1_460px] flex-col justify-center gap-4.5 p-[clamp(32px,5vw,64px)]">
                        <h2 id="historias" className="mk-h m-0 text-[clamp(36px,4vw,54px)] leading-[1.04]">
                            Histórias de clientes
                        </h2>
                        <p className="m-0 text-(--mk-muted)">
                            Publicaremos aqui os primeiros casos, com números medidos pelos próprios escritórios e
                            autorização por escrito para divulgar.
                        </p>
                    </div>
                </div>
            </Wrap>
        </section>
    );
}

function JoinBand() {
    return (
        <section aria-labelledby="participar" className="bg-(--mk-floresta) py-20 lg:py-30 text-(--mk-salvia)">
            <Wrap className="flex flex-wrap items-center gap-x-20 gap-y-12">
                <h2 id="participar" className="mk-h mk-h2 m-0 flex-[1_1_560px]">
                    Quer ser um dos escritórios fundadores?
                </h2>
                <div className="flex flex-[1_1_320px] flex-col items-start gap-5">
                    <p className="m-0 text-(--mk-muted-dark)">
                        Conte como o escritório trabalha hoje. Respondemos com uma demonstração montada para o seu
                        perfil.
                    </p>
                    <LinkButton href="/contato">Quero participar</LinkButton>
                </div>
            </Wrap>
        </section>
    );
}

/** /clientes on the marketing host: the founding-firms programme; no logos or testimonials yet. */
export default function Clientes() {
    return (
        <MarketingLayout>
            <ClientsHero />
            <Program />
            <Stories />
            <JoinBand />
        </MarketingLayout>
    );
}
