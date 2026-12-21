import { cn } from '../ui';
import { CHECK_PATH, Icon, Photo, SectionIntro, Wrap } from './blocks';
import { AREA_TABS, SIZE_PLANS, type SizePlan, TEAMS } from './solucoes-data';
import { CivelPanel, ContratosPanel, TrabalhistaPanel, TributarioPanel } from './SolucoesPanels';
import MarketingTabs from './tabs';

function PlanItems({ items, dark }: { items: readonly string[]; dark: boolean }) {
    return (
        <ul className="m-0 flex list-none flex-col gap-2.5 p-0">
            {items.map((item) => (
                <li key={item} className="flex gap-2.5 text-base">
                    <Icon
                        d={CHECK_PATH}
                        size={18}
                        stroke={2}
                        className={cn('mt-1', dark ? 'text-(--mk-lime)' : 'text-(--mk-link)')}
                    />
                    {item}
                </li>
            ))}
        </ul>
    );
}

function PlanCard({ plan }: { plan: SizePlan }) {
    const dark = plan.featured;
    const muted = dark ? 'text-(--mk-muted-dark)' : 'text-(--mk-muted)';
    return (
        <li
            className={cn(
                'flex flex-col gap-4 rounded-3xl border p-9 shadow-[0_30px_70px_rgb(10_46_38/0.16)]',
                dark
                    ? 'border-(--mk-rule-dark) bg-(--mk-noite) text-(--mk-salvia)'
                    : 'border-(--mk-border) bg-(--mk-card) text-(--mk-noite)',
            )}
        >
            <span className={cn('text-[15px] font-semibold', dark ? 'text-(--mk-lime)' : 'text-(--mk-link)')}>
                Plano {plan.plan}
            </span>
            <h3 className="mk-h3 m-0 text-[40px] leading-[1.02]">{plan.title}</h3>
            <p className={cn('m-0', muted)}>{plan.text}</p>
            <span
                className={cn(
                    'border-t pt-3.5 text-sm',
                    muted,
                    dark ? 'border-(--mk-rule-dark)' : 'border-(--mk-border)',
                )}
            >
                {plan.base}
            </span>
            <PlanItems items={plan.items} dark={Boolean(dark)} />
            <span className={cn('mt-auto pt-4.5 text-[15px]', muted)}>Preço sob consulta</span>
        </li>
    );
}

export function PlansSection() {
    return (
        <section id="porte" aria-labelledby="porte-titulo" className="-mt-44 scroll-mt-4">
            <Wrap>
                <h2 id="porte-titulo" className="sr-only">
                    Planos por porte do escritório
                </h2>
                <ul className="m-0 grid list-none grid-cols-[repeat(auto-fit,minmax(min(300px,100%),1fr))] items-stretch gap-5 p-0">
                    {SIZE_PLANS.map((plan) => (
                        <PlanCard key={plan.plan} plan={plan} />
                    ))}
                </ul>
            </Wrap>
        </section>
    );
}

function AreaPanel({ id }: { id: string }) {
    if (id === 'trab') return <TrabalhistaPanel />;
    if (id === 'trib') return <TributarioPanel />;
    if (id === 'contr') return <ContratosPanel />;
    return <CivelPanel />;
}

export function AreasSection() {
    return (
        <section id="areas" aria-labelledby="areas-titulo" className="scroll-mt-4 pt-20 lg:pt-36 pb-20 lg:pb-32">
            <Wrap className="flex flex-col gap-14">
                <SectionIntro
                    id="areas-titulo"
                    title="Ferramentas para a sua área de atuação"
                    lead="Escolha uma área para ver uma das ferramentas que a equipe usa no dia a dia."
                />
                <MarketingTabs
                    label="Áreas de atuação"
                    tabs={AREA_TABS}
                    skin="light"
                    panel={(id) => <AreaPanel id={id} />}
                    panelClassName="min-h-[500px] rounded-[22px] border border-(--mk-border) bg-(--mk-card) p-5 shadow-[0_40px_90px_rgb(10_46_38/0.12)] sm:p-7.5"
                />
            </Wrap>
        </section>
    );
}

export function TeamsSection() {
    return (
        <section id="equipes" aria-labelledby="equipes-titulo" className="scroll-mt-4 bg-(--mk-surface) py-20 lg:py-32">
            <Wrap className="flex flex-col gap-12">
                <h2 id="equipes-titulo" className="mk-h mk-h2 m-0 max-w-[820px]">
                    Cada equipe com a sua rotina, todas com os mesmos dados
                </h2>
                <div className="flex flex-col">
                    {TEAMS.map((team) => (
                        <div
                            key={team.t}
                            className="flex flex-wrap items-center gap-x-10 gap-y-5 border-t border-(--mk-border-strong) py-7"
                        >
                            <Photo
                                src={team.img}
                                alt={team.alt}
                                width={team.w}
                                height={team.h}
                                sizes="(min-width: 640px) 200px, 100vw"
                                className="aspect-[3/2] w-full flex-none rounded-2xl object-cover sm:aspect-auto sm:h-35 sm:w-50"
                            />
                            <h3 className="mk-h3 m-0 flex-[1_1_240px] text-[38px]">{team.t}</h3>
                            <p className="m-0 flex-[1.4_1_340px] text-(--mk-muted)">{team.d}</p>
                            <ul className="m-0 flex flex-[1_1_260px] list-none flex-wrap gap-2 p-0">
                                {team.uses.map((use) => (
                                    <li
                                        key={use}
                                        className="rounded-full border border-(--mk-border-strong) bg-(--mk-page) px-3 py-1 text-sm"
                                    >
                                        {use}
                                    </li>
                                ))}
                            </ul>
                        </div>
                    ))}
                </div>
            </Wrap>
        </section>
    );
}
