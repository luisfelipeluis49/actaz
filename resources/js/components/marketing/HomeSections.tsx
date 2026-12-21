import { Link } from '@inertiajs/react';

import { cn } from '../ui';
import { Icon, LinkButton, Photo, Pill, SectionIntro, Wrap } from './blocks';
import { FLOW, HOME_TABS, PHOTO_CARDS, SECURITY_CARDS } from './home-data';
import { CrmPanel, FinPanel, IaPanel, PrazosPanel } from './HomePanels';
import MarketingTabs from './tabs';

export function HomeIntro() {
    return (
        <section
            aria-labelledby="home-intro"
            className="pt-[calc(min(16vw,224px)+4rem)] pb-28 lg:pt-[calc(min(16vw,224px)+6rem)]"
        >
            <Wrap className="flex flex-wrap items-end gap-x-20 gap-y-10">
                <h2 id="home-intro" className="mk-h mk-h2 m-0 flex-[1_1_640px] tracking-[-0.01em]">
                    Jurídico, CRM e Administrativo sobre os mesmos processos, clientes e documentos.
                </h2>
                <p className="mk-lead m-0 flex-[1_1_320px]">
                    O que entra pelo atendimento chega ao contencioso e ao financeiro sem planilha paralela, sem cópia e
                    sem retrabalho.
                </p>
            </Wrap>
        </section>
    );
}

export function PhotoCards() {
    return (
        <section aria-label="Para quem o ActaZ trabalha" className="pb-20 lg:pb-32">
            <Wrap className="grid grid-cols-[repeat(auto-fit,minmax(min(340px,100%),1fr))] gap-6">
                {PHOTO_CARDS.map((card) => (
                    <Link
                        key={card.photo}
                        href="/solucoes"
                        className="relative block min-h-[520px] overflow-hidden rounded-[28px] text-(--mk-salvia) no-underline"
                    >
                        <Photo
                            src={card.photo}
                            alt={card.alt}
                            width={card.width}
                            height={card.height}
                            className="absolute inset-0 size-full object-cover"
                        />
                        <div className="mk-shade absolute inset-0" />
                        <div className="absolute inset-x-0 bottom-0 flex flex-col gap-3 p-8 sm:p-10">
                            <span className="text-[15px] font-semibold text-(--mk-lime)">{card.kicker}</span>
                            <span className="mk-h3 text-[clamp(30px,3vw,42px)] leading-[1.08]">{card.title}</span>
                            <span className="max-w-md text-(--mk-muted-dark)">{card.text}</span>
                        </div>
                    </Link>
                ))}
            </Wrap>
        </section>
    );
}

function ModulePanel({ id }: { id: string }) {
    if (id === 'crm') return <CrmPanel />;
    if (id === 'fin') return <FinPanel />;
    if (id === 'ia') return <IaPanel />;
    return <PrazosPanel />;
}

export function ModulesShowcase() {
    return (
        <section aria-labelledby="home-modulos" className="mk-dark py-16 lg:py-28">
            <Wrap className="flex flex-col gap-14">
                <h2 id="home-modulos" className="mk-h mk-h2 m-0 max-w-3xl">
                    Veja cada módulo trabalhando
                </h2>
                <MarketingTabs
                    label="Módulos do ActaZ"
                    tabs={HOME_TABS}
                    skin="dark"
                    panel={(id) => <ModulePanel id={id} />}
                    panelClassName="min-h-[520px] overflow-x-auto rounded-[20px] bg-(--mk-page) p-5 text-(--mk-noite) sm:p-7"
                />
            </Wrap>
        </section>
    );
}

export function FlowSection() {
    return (
        <section aria-labelledby="home-fluxo" className="py-20 lg:py-32">
            <Wrap className="flex flex-col gap-16">
                <SectionIntro
                    id="home-fluxo"
                    title="Uma intimação, do Diário ao comprovante"
                    lead="A IA ajuda a ler e a escrever. A data do prazo, a conferência e o protocolo ficam com regras fixas e com pessoas."
                />
                <ol className="m-0 grid list-none grid-cols-[repeat(auto-fit,minmax(150px,1fr))] border-t-2 border-(--mk-noite) p-0">
                    {FLOW.map((step) => (
                        <li key={step.t} className="relative flex flex-col gap-2.5 pt-5.5 pr-4.5">
                            <span
                                aria-hidden="true"
                                className={cn(
                                    'absolute -top-2 left-0 size-3.5 rounded-full border-2 border-(--mk-salvia)',
                                    step.dot,
                                )}
                            />
                            <span className="mk-mono text-sm text-(--mk-muted)">{step.when}</span>
                            <strong className="text-[19px] leading-tight font-semibold">{step.t}</strong>
                            <span className="text-[15px] text-(--mk-muted)">{step.d}</span>
                            <span className="self-start">
                                <Pill tone={step.tone}>{step.who}</Pill>
                            </span>
                        </li>
                    ))}
                </ol>
            </Wrap>
        </section>
    );
}

export function SecurityPanel() {
    return (
        <section aria-labelledby="home-seguranca" className="pb-20 lg:pb-36">
            <Wrap>
                <div className="flex flex-wrap gap-14 rounded-[28px] bg-(--mk-floresta) p-[clamp(36px,6vw,80px)] text-(--mk-salvia)">
                    <div className="flex flex-[1_1_380px] flex-col gap-5.5">
                        <h2 id="home-seguranca" className="mk-h mk-h2-sm m-0">
                            O sigilo do cliente não é uma configuração opcional
                        </h2>
                        <p className="m-0 text-(--mk-muted-dark)">
                            Segurança, LGPD e sigilo profissional orientam como os dados são guardados, quem pode vê-los
                            e o que pode ou não sair do sistema.
                        </p>
                        <p className="m-0 text-[15px] text-(--mk-muted-dark-2)">
                            LGPD, Lei 13.709/2018. Estatuto da Advocacia, Lei 8.906/1994. Segredo de justiça, Art. 189
                            do CPC.
                        </p>
                        <LinkButton href="/seguranca" kind="outline-lime" className="self-start">
                            Ver como protegemos os dados
                        </LinkButton>
                    </div>
                    <ul className="m-0 grid flex-[1.2_1_440px] list-none grid-cols-[repeat(auto-fit,minmax(220px,1fr))] gap-3.5 p-0">
                        {SECURITY_CARDS.map((card) => (
                            <li
                                key={card.t}
                                className="flex flex-col gap-2.5 rounded-2xl border border-(--mk-rule-dark-2) bg-[rgb(242_244_239/0.06)] p-5.5"
                            >
                                <Icon d={card.icon} size={26} className="text-(--mk-lime)" />
                                <strong className="text-[17px] font-semibold">{card.t}</strong>
                                <span className="text-[15px] text-(--mk-muted-dark)">{card.d}</span>
                            </li>
                        ))}
                    </ul>
                </div>
            </Wrap>
        </section>
    );
}
