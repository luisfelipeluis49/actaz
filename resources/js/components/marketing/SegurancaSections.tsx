import { cn } from '../ui';
import { CheckList, Icon, LinkButton, Photo, SectionIntro, Wrap } from './blocks';
import ProductScreen from './ProductScreen';
import { AI_FLOW, CONTROLS, PILLARS } from './seguranca-data';

export function Pillars() {
    return (
        <section aria-label="Pilares de segurança" className="py-20 lg:py-32">
            <Wrap>
                <ul className="m-0 grid list-none grid-cols-[repeat(auto-fit,minmax(min(440px,100%),1fr))] border-t-2 border-(--mk-noite) p-0">
                    {PILLARS.map((pillar) => (
                        <li key={pillar.t} className="flex gap-6 border-b border-(--mk-border) py-10 pr-12">
                            <Icon d={pillar.icon} size={40} stroke={1.4} className="text-(--mk-link)" />
                            <div className="flex flex-col gap-2.5">
                                <h2 className="mk-h3 m-0 text-[38px]">{pillar.t}</h2>
                                <p className="m-0 text-(--mk-muted)">{pillar.d}</p>
                                <span className="text-sm text-(--mk-link)">{pillar.ref}</span>
                            </div>
                        </li>
                    ))}
                </ul>
            </Wrap>
        </section>
    );
}

export function ControlsSection() {
    return (
        <section aria-labelledby="controles" className="mk-dark py-20 lg:py-32">
            <Wrap className="flex flex-col gap-14">
                <div className="flex max-w-3xl flex-col gap-5">
                    <h2 id="controles" className="mk-h m-0 text-[clamp(36px,4.2vw,54px)]">
                        Controles que a administração configura e audita
                    </h2>
                    <p className="m-0 text-(--mk-muted-dark)">
                        A administração configura a autenticação, os perfis e os acessos emergenciais. Em cada processo
                        sigiloso, dá para ver quem pode abrir e quem já abriu.
                    </p>
                    <div className="text-(--mk-muted-dark)">
                        <CheckList
                            dark
                            items={CONTROLS.map((c) => (
                                <>
                                    <strong className="font-semibold text-(--mk-salvia)">{c.t}.</strong> {c.d}
                                </>
                            ))}
                        />
                    </div>
                </div>
                <ProductScreen id="sigilo" />
            </Wrap>
        </section>
    );
}

function Arrow() {
    return (
        <div
            aria-hidden="true"
            className="flex shrink-0 basis-16 items-center justify-center max-md:basis-full max-md:rotate-90 max-md:py-2"
        >
            <svg width="40" height="20" viewBox="0 0 40 20" fill="none" stroke="currentColor" strokeWidth="1.6">
                <path d="M2 10h34M28 3l8 7-8 7" />
            </svg>
        </div>
    );
}

type Step = (typeof AI_FLOW)[number];

function FlowStep({ step }: { step: Step }) {
    const { dark } = step;
    return (
        <div
            className={cn(
                'flex flex-[1_1_240px] flex-col gap-2.5 rounded-[20px] p-7',
                dark ? 'bg-(--mk-floresta) text-(--mk-salvia)' : 'border border-(--mk-border) bg-(--mk-card)',
            )}
        >
            <span className={cn('text-[15px] font-semibold', dark ? 'text-(--mk-lime)' : 'text-(--mk-muted)')}>
                {step.kicker}
            </span>
            <strong className="mk-h3 text-[30px] leading-[1.1]">{step.title}</strong>
            <span className={cn('text-[15px]', dark ? 'text-(--mk-muted-dark)' : 'text-(--mk-muted)')}>
                {step.text}
            </span>
        </div>
    );
}

function NeverLeaves() {
    return (
        <div className="flex flex-wrap items-center gap-x-8 gap-y-4 rounded-[20px] bg-[#fee4e2] px-7 py-6 text-[#912018]">
            <Icon d="M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM5.6 5.6l12.8 12.8" size={30} stroke={1.7} />
            <strong className="text-[19px] font-semibold">Nunca saem do ActaZ</strong>
            <span className="flex-[1_1_420px]">
                Processos em segredo de justiça, documentos sigilosos e credenciais de tribunais. E nenhum prazo é
                calculado por IA.
            </span>
        </div>
    );
}

export function AiBoundary() {
    return (
        <section aria-labelledby="ia-limites" className="py-20 lg:py-36">
            <Wrap className="flex flex-col gap-16">
                <SectionIntro
                    id="ia-limites"
                    title="O que chega à IA, e o que nunca sai"
                    lead="A IA é ativada por escritório e funciona com regras fixas, verificadas por testes automatizados."
                />
                <ol className="m-0 flex list-none flex-wrap items-stretch p-0">
                    {AI_FLOW.map((step, index) => (
                        <li key={step.kicker} className="contents">
                            {index > 0 && <Arrow />}
                            <FlowStep step={step} />
                        </li>
                    ))}
                </ol>
                <NeverLeaves />
            </Wrap>
        </section>
    );
}

export function SecurityContact() {
    return (
        <section aria-labelledby="duvidas" className="pb-20 lg:pb-36">
            <Wrap>
                <div className="flex flex-wrap items-stretch overflow-hidden rounded-[28px] bg-(--mk-floresta) text-(--mk-salvia)">
                    <Photo
                        src="courthouse"
                        alt="Colunas de um tribunal vistas de baixo"
                        width={1800}
                        height={1200}
                        className="min-h-[360px] w-full flex-[1_1_380px] object-cover"
                    />
                    <div className="flex flex-[1.2_1_440px] flex-col justify-center gap-7 p-[clamp(36px,5vw,64px)]">
                        <h2 id="duvidas" className="mk-h m-0 text-[clamp(34px,3.8vw,50px)]">
                            Tire suas dúvidas sobre segurança e LGPD com a nossa equipe
                        </h2>
                        <LinkButton href="/contato" className="self-start">
                            Falar com a equipe
                        </LinkButton>
                    </div>
                </div>
            </Wrap>
        </section>
    );
}
