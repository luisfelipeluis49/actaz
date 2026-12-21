import type { ReactNode } from 'react';

import { cn } from '../ui';
import { Pill } from './blocks';
import { AGENT_PLAN, buildCalendar, CALENDAR_LEGEND, CASH_BARS, type CalendarCell, KANBAN, TITLES } from './home-data';

/** Title row shared by the four illustrations: heading on the left, a note on the right. */
function PanelHead({ title, note }: { title: string; note: string }) {
    return (
        <div className="flex flex-wrap items-baseline justify-between gap-2">
            <strong className="mk-h3 text-[30px]">{title}</strong>
            <span className="text-[13px] text-(--mk-muted)">{note}</span>
        </div>
    );
}

const CELL_CLASS: Record<CalendarCell['kind'], string> = {
    weekday: 'border border-(--mk-border) bg-(--mk-card)',
    weekend: 'border border-transparent text-[#5e6e67]',
    intimacao: 'border-2 border-(--mk-link) bg-(--mk-card)',
    holiday: 'border border-(--mk-border) bg-[#fee4e2] text-[#912018] line-through',
    due: 'border border-(--mk-lime) bg-(--mk-lime) text-(--mk-noite)',
};

function DayCell({ cell }: { cell: CalendarCell }) {
    return (
        <div className={cn('flex h-[54px] flex-col justify-between rounded-[10px] px-2 py-1.5', CELL_CLASS[cell.kind])}>
            <span className="text-[13px] font-medium">{cell.day}</span>
            <span className="self-end text-[11px]">{cell.count}</span>
        </div>
    );
}

const SWATCH: Record<(typeof CALENDAR_LEGEND)[number]['swatch'], string> = {
    intimacao: 'border-2 border-(--mk-link)',
    holiday: 'bg-[#fee4e2]',
    due: 'bg-(--mk-lime)',
};

export function PrazosPanel() {
    return (
        <div className="flex flex-col gap-4">
            <PanelHead title="Contestação, março de 2027" note="Exemplo ilustrativo, TJSP" />
            <div className="grid grid-cols-7 gap-1.5 text-center text-xs text-(--mk-muted)">
                {['seg', 'ter', 'qua', 'qui', 'sex', 'sáb', 'dom'].map((weekday) => (
                    <span key={weekday}>{weekday}</span>
                ))}
            </div>
            <div className="grid grid-cols-7 gap-1.5">
                {buildCalendar().map((cell) => (
                    <DayCell key={cell.day} cell={cell} />
                ))}
            </div>
            <ul className="m-0 flex list-none flex-wrap gap-x-5 gap-y-2 p-0 text-[13px] text-(--mk-muted)">
                {CALENDAR_LEGEND.map((item) => (
                    <li key={item.text} className="flex items-center gap-1.5">
                        <span aria-hidden="true" className={cn('size-3 rounded-[3px]', SWATCH[item.swatch])} />
                        {item.text}
                    </li>
                ))}
            </ul>
        </div>
    );
}

export function CrmPanel() {
    return (
        <div className="flex flex-col gap-4">
            <PanelHead title="Funil de atendimento" note="Dados fictícios" />
            <div className="grid grid-cols-2 gap-2.5 lg:grid-cols-4">
                {KANBAN.map((column) => (
                    <div key={column.name} className="flex min-h-80 flex-col gap-2 rounded-xl bg-(--mk-surface) p-2.5">
                        <span className="flex justify-between px-1 text-[13px] font-semibold">
                            {column.name}
                            <span className="font-normal text-(--mk-muted)">{column.n}</span>
                        </span>
                        {column.cards.map((card) => (
                            <div
                                key={card.t}
                                className="flex flex-col gap-1.5 rounded-[10px] border border-(--mk-border) bg-(--mk-card) px-3 py-2.5 text-[13px]"
                            >
                                <strong className="font-semibold">{card.t}</strong>
                                <span className="text-(--mk-muted)">{card.who}</span>
                                <span className="flex items-center justify-between gap-1">
                                    <Pill tone="info">{card.ch}</Pill>
                                    <span className="mk-mono">{card.v}</span>
                                </span>
                            </div>
                        ))}
                    </div>
                ))}
            </div>
        </div>
    );
}

function Legend({ swatch, label }: { swatch: string; label: string }) {
    return (
        <span className="flex items-center gap-1.5">
            <span aria-hidden="true" className={cn('size-3 rounded-[3px]', swatch)} />
            {label}
        </span>
    );
}

function CashChart() {
    return (
        <div className="flex h-64 gap-4 px-2">
            {CASH_BARS.map((bar) => (
                <div key={bar.m} className="flex flex-1 flex-col">
                    <div className="flex flex-1 items-end justify-center gap-1 border-b border-(--mk-border)">
                        <span className="w-2/5 rounded-t bg-(--mk-floresta)" style={{ height: `${bar.received}%` }} />
                        <span className="w-2/5 rounded-t bg-(--mk-lime)" style={{ height: `${bar.paid}%` }} />
                    </div>
                    <span className="pt-1.5 text-center text-xs text-(--mk-muted)">{bar.m}</span>
                </div>
            ))}
        </div>
    );
}

export function FinPanel() {
    return (
        <div className="flex flex-col gap-4.5">
            <PanelHead title="Fluxo de caixa" note="Dados fictícios" />
            <div className="flex gap-4.5 text-[13px] text-(--mk-muted)">
                <Legend swatch="bg-(--mk-floresta)" label="Recebido" />
                <Legend swatch="bg-(--mk-lime)" label="Pago" />
            </div>
            <CashChart />
            <div className="flex flex-col rounded-xl border border-(--mk-border) bg-(--mk-card)">
                {TITLES.map((row, index) => (
                    <div
                        key={row.t}
                        className={cn(
                            'flex flex-wrap items-center justify-between gap-2 px-4 py-3 text-sm',
                            index > 0 && 'border-t border-(--mk-surface)',
                        )}
                    >
                        <span>{row.t}</span>
                        <span className="flex items-center gap-3.5">
                            <span className="mk-mono">{row.v}</span>
                            <Pill tone={row.tone}>{row.s}</Pill>
                        </span>
                    </div>
                ))}
            </div>
        </div>
    );
}

function Bubble({ children, className }: { children: ReactNode; className?: string }) {
    return <div className={cn('rounded-[14px] px-4 py-3', className)}>{children}</div>;
}

export function IaPanel() {
    return (
        <div className="flex flex-col gap-3.5 text-[15px]">
            <PanelHead title="Agente de documentos" note="Dados fictícios" />
            <Bubble className="max-w-[78%] self-end rounded-br bg-(--mk-floresta) text-(--mk-salvia)">
                Revise o contrato de prestação de serviços da Silva &amp; Filhos com base no nosso playbook de
                cláusulas.
            </Bubble>
            <Bubble className="flex flex-col gap-2.5 border border-(--mk-border) bg-(--mk-card) px-4.5 py-4">
                <strong className="font-semibold">Plano proposto, aguardando sua aprovação</strong>
                {AGENT_PLAN.map((step, index) => (
                    <span key={step} className="flex gap-2.5">
                        <span className="text-[#3f6212]">{index + 1}</span>
                        {step}
                    </span>
                ))}
            </Bubble>
            <Bubble className="flex flex-col gap-2.5 border border-(--mk-border) bg-(--mk-card) px-4.5 py-4">
                <span>
                    A cláusula de reajuste usa IGP-M, mas o modelo aprovado do escritório prevê IPCA. A multa rescisória
                    de 30% está acima do limite do playbook.
                </span>
                <span className="flex flex-wrap gap-1.5">
                    <Pill tone="gold">Cláusula 7.2 do playbook</Pill>
                    <Pill tone="gold">Art. 413 do Código Civil</Pill>
                </span>
            </Bubble>
            <div className="flex justify-end gap-2 text-sm">
                <span className="rounded-full border border-(--mk-muted-dark-2) px-4 py-2">Editar plano</span>
                <span className="rounded-full bg-(--mk-floresta) px-4 py-2 text-white">Aprovar e executar</span>
            </div>
        </div>
    );
}
