import type { CSSProperties } from 'react';

import { Icon, Pill } from './blocks';
import { HERO_DEADLINES, SIDEBAR_ITEMS } from './home-data';
import { Avatar, Figure, MockTable } from './mock';
import { Wordmark } from './Brand';

function Sidebar() {
    return (
        <aside className="m-2.5 flex w-52 shrink-0 flex-col gap-0.5 rounded-2xl border border-(--mk-border) bg-(--mk-card)/70 px-3 py-4 text-sm">
            <Wordmark tone="light" className="px-2 pb-3.5 text-[26px]" />
            {SIDEBAR_ITEMS.map((item) => (
                <span
                    key={item}
                    className={`flex justify-between rounded-lg px-2.5 py-2 ${item === 'Prazos' ? 'bg-(--mk-card) font-semibold shadow-sm' : 'text-(--mk-muted)'}`}
                >
                    {item}
                    {item === 'Publicações' && <Pill tone="info">27</Pill>}
                </span>
            ))}
            <span className="mt-auto border-t border-(--mk-border) px-2.5 pt-3 text-xs text-(--mk-muted)">
                Escritório Modelo
                <br />
                Dados fictícios
            </span>
        </aside>
    );
}

function StatCards() {
    const stats = [
        { label: 'Prazos nesta semana', value: '14', pill: <Pill tone="fatal">3 fatais</Pill> },
        { label: 'Publicações novas', value: '27', pill: <Pill tone="info">DJEN e DJEs</Pill> },
        { label: 'A receber no mês', value: 'R$ 48.320,00', pill: <Pill tone="ok">31 títulos</Pill> },
    ];
    return (
        <div className="grid grid-cols-3 gap-3">
            {stats.map((stat) => (
                <div
                    key={stat.label}
                    className="flex flex-col items-start gap-0.5 rounded-2xl border border-(--mk-border) bg-(--mk-card)/80 px-4 py-3.5"
                >
                    <span className="text-[13px] text-(--mk-muted)">{stat.label}</span>
                    <Figure className={stat.value.length > 4 ? 'text-[26px] leading-[1.5]' : undefined}>
                        {stat.value}
                    </Figure>
                    {stat.pill}
                </div>
            ))}
        </div>
    );
}

function DeadlinesCard() {
    const rows = HERO_DEADLINES.map((d) => ({
        cells: [d.act, d.cnj, <Avatar key="a" initials={d.who} size={26} />, d.due],
        status: { label: d.status, tone: d.tone },
    }));
    return (
        <div className="min-w-0 flex-1 overflow-hidden rounded-2xl border border-(--mk-border) bg-(--mk-card)">
            <div className="flex items-center justify-between px-4 py-3.5">
                <strong className="mk-h3 text-2xl">Próximos prazos</strong>
                <span className="text-xs text-(--mk-muted)">Dias úteis, Art. 219 CPC</span>
            </div>
            <MockTable columns={['Ato', 'Processo', 'Resp.', 'Vence', 'Situação']} rows={rows} mono={[1, 3]} />
        </div>
    );
}

const PLAN_STEPS = [
    { done: true, text: 'Ler a intimação capturada no DJEN' },
    { done: true, text: 'Conferir o prazo no calendário do TJSP' },
    { done: false, text: 'Preparar a minuta com fontes citadas' },
];

function AgentCard() {
    return (
        <div className="flex w-60 shrink-0 flex-col gap-2.5 rounded-2xl bg-(--mk-noite) p-4 text-[13px] text-[#e3ece7]">
            <span className="flex items-center gap-2 font-semibold text-(--mk-lime)">
                <Icon d="M12 3l1.9 5.1L19 10l-5.1 1.9L12 17l-1.9-5.1L5 10l5.1-1.9z" size={16} stroke={1.8} />
                Agente de prazos
            </span>
            <strong className="text-[15px] font-semibold text-white">Plano para a contestação</strong>
            {PLAN_STEPS.map((step) => (
                <span key={step.text} className="flex gap-2">
                    <span className={step.done ? 'text-(--mk-z-dark)' : 'text-(--mk-muted-dark-2)'}>
                        {step.done ? '✓' : '○'}
                    </span>
                    {step.text}
                </span>
            ))}
            <div className="mt-auto flex gap-2">
                <span className="flex-1 rounded-lg border border-(--mk-rule-dark-2) p-2 text-center">Editar</span>
                <span className="flex-1 rounded-lg bg-(--mk-lime) p-2 text-center font-semibold text-(--mk-tinta)">
                    Aprovar
                </span>
            </div>
        </div>
    );
}

function SearchBar() {
    return (
        <div className="flex items-center gap-2.5 rounded-2xl border border-(--mk-border) bg-(--mk-card)/70 px-3 py-2.5">
            <span className="flex flex-1 justify-between rounded-full border border-(--mk-border) bg-(--mk-card) px-3.5 py-2 text-[13px] text-(--mk-muted)">
                Buscar ações, processos e clientes…
                <span className="rounded border border-(--mk-border) px-1.5 text-[11px]">Ctrl K</span>
            </span>
            <Avatar initials="MS" size={32} />
        </div>
    );
}

function Toast() {
    return (
        <div className="mk-toast absolute -top-8 right-6 hidden w-80 gap-3 rounded-2xl bg-(--mk-card) p-3.5 text-[13px] text-(--mk-noite) shadow-2xl lg:flex">
            <span className="grid size-9 shrink-0 place-items-center rounded-xl bg-[#dff1f5] text-[#155e75]">
                <Icon d="M4 4h16v16H4zM8 9h8M8 13h8M8 17h5" size={18} stroke={1.8} />
            </span>
            <span className="flex flex-col gap-0.5">
                <strong className="font-semibold">Nova intimação capturada no DJEN</strong>
                <span className="text-(--mk-muted)">
                    TJSP, contestação. Prazo de 15 dias úteis calculado: vence em 30/03/2027.
                </span>
            </span>
        </div>
    );
}

const FIT = { '--mk-fit-w': 1124, '--mk-fit-h': 560 } as CSSProperties;

/**
 * Decorative product window under the hero (fictitious data; hidden from assistive technology).
 * The ERP is a desktop product, so the window keeps its desktop layout and scales down on phones.
 */
export default function HeroDashboard() {
    return (
        <div aria-hidden="true" className="mk-wrap relative z-[2] -mb-[min(16%,224px)]">
            <div className="mk-rise relative rounded-[10px] border border-[rgb(242_244_239/0.28)] bg-[rgb(242_244_239/0.16)] p-1 shadow-[0_60px_120px_rgb(4_20_16/0.55)] backdrop-blur-sm sm:rounded-[22px] sm:p-2.5">
                <div className="mk-fit rounded-md sm:rounded-[14px]" style={FIT}>
                    <div className="mk-fit-stage flex bg-(--mk-surface) text-(--mk-noite)">
                        <Sidebar />
                        <div className="flex min-w-0 flex-1 flex-col gap-3 p-2.5 pr-3.5 pb-3.5 pl-1">
                            <SearchBar />
                            <StatCards />
                            <div className="flex min-h-0 flex-1 gap-3">
                                <DeadlinesCard />
                                <AgentCard />
                            </div>
                        </div>
                    </div>
                </div>
                <Toast />
            </div>
        </div>
    );
}
