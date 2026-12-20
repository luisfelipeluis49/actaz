import type { ReactNode } from 'react';

import { Pill } from './blocks';
import { CALC_INPUTS, CALC_OUTPUTS, CLAUSES, HEARINGS } from './solucoes-data';

function Head({ title, note }: { title: string; note: ReactNode }) {
    return (
        <div className="flex flex-wrap items-baseline justify-between gap-2">
            <strong className="mk-h3 text-[30px]">{title}</strong>
            <span className="text-[13px] text-(--mk-muted)">{note}</span>
        </div>
    );
}

export function CivelPanel() {
    return (
        <div className="flex flex-col gap-4">
            <Head title="Audiências da semana" note="Dados fictícios" />
            <ul className="m-0 flex list-none flex-col gap-4 p-0">
                {HEARINGS.map((hearing) => (
                    <li
                        key={hearing.t}
                        className="flex flex-wrap items-center gap-4.5 rounded-[14px] border border-(--mk-border) px-4 py-3.5"
                    >
                        <div className="w-16 shrink-0 border-r border-(--mk-border) pr-3.5 text-center">
                            <div className="mk-h3 text-[30px] leading-none">{hearing.day}</div>
                            <div className="text-xs text-(--mk-muted)">{hearing.wd}</div>
                        </div>
                        <div className="flex flex-[1_1_260px] flex-col">
                            <strong className="font-semibold">{hearing.t}</strong>
                            <span className="text-sm text-(--mk-muted)">{hearing.where}</span>
                        </div>
                        <span className="mk-mono text-sm">{hearing.time}</span>
                        <Pill tone={hearing.tone}>{hearing.mode}</Pill>
                    </li>
                ))}
            </ul>
        </div>
    );
}

export function TrabalhistaPanel() {
    return (
        <div className="flex flex-col gap-4.5">
            <Head title="Verbas rescisórias" note="Cálculo parcial, exemplo ilustrativo" />
            <div className="grid grid-cols-[repeat(auto-fit,minmax(170px,1fr))] gap-3">
                {CALC_INPUTS.map((input) => (
                    <div
                        key={input.l}
                        className="flex flex-col rounded-[10px] border border-(--mk-border-strong) px-3.5 py-2.5"
                    >
                        <span className="text-xs text-(--mk-muted)">{input.l}</span>
                        <span className="mk-mono text-base">{input.v}</span>
                    </div>
                ))}
            </div>
            <div className="rounded-[14px] bg-(--mk-salvia) px-4.5 py-1.5">
                {CALC_OUTPUTS.map((output) => (
                    <div key={output.l} className="flex justify-between gap-3 border-b border-(--mk-border) py-3">
                        <span>
                            {output.l}
                            <span className="block text-[13px] text-(--mk-muted)">{output.how}</span>
                        </span>
                        <span className="mk-mono font-medium">{output.v}</span>
                    </div>
                ))}
                <div className="flex items-center justify-between py-3.5 font-semibold">
                    <span>Total parcial</span>
                    <span className="mk-h3 text-[28px] tabular-nums">R$ 14.431,20</span>
                </div>
            </div>
            <span className="text-[13px] text-(--mk-muted)">
                Premissas: dispensa sem justa causa, aviso prévio indenizado de 42 dias (Lei 12.506/2011). Nada é salvo.
            </span>
        </div>
    );
}

const SV8_TEXT =
    'São inconstitucionais o parágrafo único do artigo 5º do Decreto-Lei nº 1.569/1977 e os artigos 45 e 46 da Lei nº 8.212/1991, que tratam de prescrição e decadência de crédito tributário.';

export function TributarioPanel() {
    return (
        <div className="flex flex-col gap-4.5">
            <Head title="Súmula Vinculante 8" note={<Pill tone="ok">Vigente</Pill>} />
            <blockquote className="mk-h3 m-0 rounded-[14px] bg-(--mk-salvia) px-6.5 py-5.5 text-2xl leading-[1.35]">
                {SV8_TEXT}
            </blockquote>
            <dl className="m-0 grid grid-cols-[repeat(auto-fit,minmax(170px,1fr))] gap-3 text-sm">
                {[
                    ['Tribunal', 'Supremo Tribunal Federal'],
                    ['Fonte', 'Portal oficial do STF'],
                    ['Alterações', 'Monitoradas diariamente'],
                ].map(([label, value]) => (
                    <div key={label} className="rounded-xl border border-(--mk-border) px-3.5 py-3">
                        <dt className="text-(--mk-muted)">{label}</dt>
                        <dd className="m-0">{value}</dd>
                    </div>
                ))}
            </dl>
            <span className="text-sm text-(--mk-muted)">
                Os agentes só citam súmulas, temas e artigos que existem nesta base. Uma citação que não confere é
                descartada.
            </span>
        </div>
    );
}

const CLAUSE_HEADS = ['Cláusula', 'Contrato recebido', 'Playbook do escritório', 'Situação'];

function ClauseTable() {
    return (
        <div className="overflow-hidden rounded-[14px] border border-(--mk-border)">
            <table className="w-full border-collapse text-left text-sm">
                <thead>
                    <tr className="bg-(--mk-surface-row) text-(--mk-muted)">
                        {CLAUSE_HEADS.map((head) => (
                            <th key={head} scope="col" className="px-3.5 py-2.5 font-medium">
                                {head}
                            </th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {CLAUSES.map((clause) => (
                        <tr key={clause.k} className="border-t border-(--mk-surface)">
                            <th scope="row" className="px-3.5 py-3 text-left font-medium">
                                {clause.k}
                            </th>
                            <td className="px-3.5 py-3">{clause.got}</td>
                            <td className="px-3.5 py-3 text-(--mk-muted)">{clause.want}</td>
                            <td className="px-3.5 py-3">
                                <Pill tone={clause.tone}>{clause.s}</Pill>
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

export function ContratosPanel() {
    return (
        <div className="flex flex-col gap-4">
            <Head title="Revisão contra o playbook" note="Contrato fictício" />
            <ClauseTable />
            <span className="text-sm text-(--mk-muted)">
                O agente aponta as divergências e salva uma minuta como rascunho. A decisão sobre cada cláusula é do
                advogado.
            </span>
        </div>
    );
}
