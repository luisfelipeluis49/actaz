import { CheckList, Icon, LinkButton, Photo, Wrap } from '../../components/marketing/blocks';
import ContactForm from '../../components/marketing/ContactForm';
import { DEMO_POINTS, STEPS, VALUES } from '../../components/marketing/empresa-data';
import MarketingLayout from '../../layouts/MarketingLayout';

function CompanyHero() {
    return (
        <section className="mk-dark py-16 lg:py-28">
            <Wrap className="flex flex-wrap items-stretch gap-14">
                <div className="flex flex-[1.2_1_520px] flex-col justify-center gap-7">
                    <h1 className="mk-h1 m-0 text-[clamp(46px,5.6vw,80px)]">
                        Software jurídico com o rigor que a advocacia exige
                    </h1>
                    <p className="m-0 max-w-[520px] text-[19px] text-(--mk-muted-dark)">
                        Construímos o ActaZ para que escritórios brasileiros tenham um só sistema para o Jurídico, o CRM
                        e o Administrativo, sem abrir mão do sigilo profissional.
                    </p>
                </div>
                <div
                    role="img"
                    aria-label="Estatueta de bronze de Têmis com a balança"
                    className="mk-photo-themis-bronze min-h-[520px] flex-[1_1_400px] rounded-[28px]"
                />
            </Wrap>
        </section>
    );
}

function Values() {
    return (
        <section aria-label="Princípios" className="py-20 lg:py-32">
            <Wrap>
                <ul className="m-0 grid list-none grid-cols-[repeat(auto-fit,minmax(min(300px,100%),1fr))] gap-12 p-0">
                    {VALUES.map((value) => (
                        <li key={value.t} className="flex flex-col gap-4">
                            <Icon d={value.icon} size={40} stroke={1.4} className="text-(--mk-link)" />
                            <h2 className="mk-h3 m-0 text-[42px] leading-[1.02]">{value.t}</h2>
                            <p className="m-0 text-(--mk-muted)">{value.d}</p>
                        </li>
                    ))}
                </ul>
            </Wrap>
        </section>
    );
}

function Stages() {
    return (
        <section aria-labelledby="etapas" className="bg-(--mk-surface) py-20 lg:py-32">
            <Wrap className="flex flex-col gap-14">
                <div className="flex flex-wrap items-end gap-x-20 gap-y-6">
                    <h2 id="etapas" className="mk-h mk-h2 m-0 flex-[1_1_560px]">
                        Doze etapas entregues
                    </h2>
                    <p className="mk-lead m-0 flex-[1_1_320px]">
                        Construímos o ActaZ em etapas fechadas, cada uma com critérios de saída e testes antes de seguir
                        para a próxima.
                    </p>
                </div>
                <ol className="m-0 grid list-none grid-cols-[repeat(auto-fit,minmax(min(260px,100%),1fr))] gap-3 p-0">
                    {STEPS.map((step) => (
                        <li
                            key={step.n}
                            className="flex items-baseline gap-4.5 rounded-2xl bg-(--mk-salvia) px-6 py-5.5"
                        >
                            <span className="mk-h3 min-w-11.5 text-[34px] leading-none text-(--mk-link)">{step.n}</span>
                            <span className="flex flex-col gap-0.5">
                                <strong className="font-semibold">{step.t}</strong>
                                <span className="text-[15px] text-(--mk-muted)">{step.d}</span>
                            </span>
                        </li>
                    ))}
                </ol>
            </Wrap>
        </section>
    );
}

function CareersCard() {
    return (
        <article
            id="carreiras"
            className="flex scroll-mt-4 flex-col overflow-hidden rounded-[28px] bg-(--mk-floresta) text-(--mk-salvia)"
        >
            <Photo
                src="portrait"
                alt="Profissional sorrindo no escritório"
                width={900}
                height={1350}
                className="h-[300px] w-full object-cover object-[center_25%]"
            />
            <div className="flex flex-1 flex-col gap-4.5 px-12 pt-10 pb-12">
                <span className="text-[15px] font-semibold text-(--mk-lime)">Carreiras</span>
                <h2 className="mk-h3 m-0 text-[clamp(38px,4vw,54px)] leading-[1.02]">Trabalhe com a gente</h2>
                <LinkButton href="/contato" kind="outline-lime" className="mt-auto self-start">
                    Fale com a equipe
                </LinkButton>
            </div>
        </article>
    );
}

function PressCard() {
    return (
        <article
            id="imprensa"
            className="flex scroll-mt-4 flex-col overflow-hidden rounded-[28px] border border-(--mk-border) bg-white"
        >
            <Photo
                src="sp-panorama"
                alt="Vista aérea de São Paulo"
                width={1800}
                height={1013}
                className="h-[300px] w-full object-cover"
            />
            <div className="flex flex-1 flex-col gap-4.5 px-12 pt-10 pb-12">
                <span className="text-[15px] font-semibold text-(--mk-link)">Imprensa</span>
                <h2 className="mk-h3 m-0 text-[clamp(38px,4vw,54px)] leading-[1.02]">Notícias e contato</h2>
                <p className="m-0 text-(--mk-muted)">Para pedidos de imprensa, use o canal de contato do ActaZ.</p>
                <LinkButton href="/contato" kind="outline" className="mt-auto self-start">
                    Fale com a equipe
                </LinkButton>
            </div>
        </article>
    );
}

function Cards() {
    return (
        <section aria-label="Carreiras e imprensa" className="py-20 lg:py-32">
            <Wrap className="grid grid-cols-[repeat(auto-fit,minmax(min(380px,100%),1fr))] gap-6">
                <CareersCard />
                <PressCard />
            </Wrap>
        </section>
    );
}

function DemoSection() {
    return (
        <section id="demonstracao" aria-labelledby="empresa-demo" className="mk-dark scroll-mt-4 py-20 lg:py-32">
            <Wrap className="flex flex-wrap items-start gap-x-20 gap-y-12">
                <div className="flex flex-[1_1_380px] flex-col gap-5">
                    <h2 id="empresa-demo" className="mk-h m-0 text-[clamp(38px,4.4vw,60px)] leading-[1.04]">
                        Solicite uma demonstração do ActaZ
                    </h2>
                    <p className="m-0 max-w-xl text-(--mk-muted-dark)">
                        Agendamos uma apresentação guiada pelos módulos, com dados fictícios, conforme o perfil do
                        escritório.
                    </p>
                    <div className="text-(--mk-muted-dark)">
                        <CheckList dark items={DEMO_POINTS} />
                    </div>
                </div>
                <div className="flex-[1.3_1_480px] rounded-3xl bg-(--mk-salvia) p-6 text-(--mk-noite) sm:p-9">
                    <ContactForm labelledBy="empresa-demo" />
                </div>
            </Wrap>
        </section>
    );
}

/** /empresa: principles, the twelve delivered stages, careers/press cards and a demo invitation. */
export default function Empresa() {
    return (
        <MarketingLayout>
            <CompanyHero />
            <Values />
            <Stages />
            <Cards />
            <DemoSection />
        </MarketingLayout>
    );
}
