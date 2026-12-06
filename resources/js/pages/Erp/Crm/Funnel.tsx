import { Head, Link, router, usePage } from '@inertiajs/react';
import { proposalText } from '../../../i18n/proposals';
import { type FormEvent, useRef, useState } from 'react';
import { CrmField, crmButton, crmField } from '../../../components/crm/Fields';
import FunnelStages, { type Stage } from '../../../components/crm/FunnelStages';
import OpportunityConflicts, {
    type ConflictBlock,
    ConflictResults,
    readConflictBlock,
} from '../../../components/crm/OpportunityConflicts';
import { busyProps, usePendingFocus } from '../../../components/crm/focus';
import { formatIsoDateBR } from '../../../i18n/cases';
import { checklistText, followUpText, funnelText as text, lossReasons, practiceAreas } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

interface Card {
    assistant_membership_id: number | null;
    id: number;
    contact_id: number;
    contact_name: string;
    title: string;
    stage_id: number;
    practice_area: keyof typeof practiceAreas;
    responsible_member_id: number | null;
    responsible_name: string | null;
    age_days: number;
    next_follow_up_on: string | null;
    follow_up_due: boolean;
    required_checklist_pending_count: number;
}

type PendingItem = { id: number; checklist: string; label: string };

interface OlderOutcomes {
    stage_id: number;
    practice_area: Card['practice_area'];
    responsible_member_id: number | null;
    count: number;
}

interface Props {
    firm: { name: string };
    stages: Stage[];
    opportunities: Card[];
    older_outcomes: OlderOutcomes[];
    recent_outcome_days: number;
    members: { id: number; name: string }[];
    can_move: boolean;
    assistant_member_id: number;
    can_perform_legal_triage: boolean;
    can_manage_stages: boolean;
    can_manage_conflicts: boolean;
    can_manage_proposal_settings: boolean;
}

export default function Funnel({
    firm,
    stages,
    opportunities,
    older_outcomes,
    recent_outcome_days,
    members,
    can_move,
    assistant_member_id,
    can_perform_legal_triage,
    can_manage_stages,
    can_manage_conflicts,
    can_manage_proposal_settings,
}: Props) {
    const flashItems = usePage().flash.intake_pending_items;
    const pendingItems = Array.isArray(flashItems) ? (flashItems as PendingItem[]) : [];
    const [member, setMember] = useState('');
    const [area, setArea] = useState('');
    const [status, setStatus] = useState('');
    const [conflict, setConflict] = useState<{ cardId: number; report: ConflictBlock } | null>(null);
    const [error, setError] = useState('');
    const [processing, setProcessing] = useState(false);
    const [dragged, setDragged] = useState<Card | null>(null);
    const [dropTarget, setDropTarget] = useState<number | null>(null);
    const [loss, setLoss] = useState<{ card: Card; to: Stage } | null>(null);
    const [reason, setReason] = useState('');
    const lossDialog = useRef<HTMLDialogElement>(null);
    const reasonControl = useRef<HTMLSelectElement>(null);
    const focusAfterRender = usePendingFocus();
    const matchesFilters = (entry: { responsible_member_id: number | null; practice_area: string }) => {
        const assigned = entry.responsible_member_id?.toString() ?? 'unassigned';
        return (!member || assigned === member) && (!area || entry.practice_area === area);
    };
    const byStage = new Map<number, Card[]>();
    for (const card of opportunities) {
        if (!matchesFilters(card)) continue;
        const cards = byStage.get(card.stage_id) ?? [];
        cards.push(card);
        byStage.set(card.stage_id, cards);
    }
    const olderByStage = new Map<number, number>();
    for (const entry of older_outcomes) {
        if (!matchesFilters(entry)) continue;
        olderByStage.set(entry.stage_id, (olderByStage.get(entry.stage_id) ?? 0) + entry.count);
    }

    function canMove(card: Card, from: Stage, to: Stage) {
        if (card.assistant_membership_id === assistant_member_id) {
            return from.id !== to.id && from.kind === 'open' && to.kind === 'open';
        }
        return (
            can_move &&
            from.id !== to.id &&
            (can_perform_legal_triage || (!from.lawyer_only && !to.lawyer_only)) &&
            (from.kind === 'open' || to.kind === 'open')
        );
    }

    function move(card: Card, to: Stage, lossReason?: string) {
        setStatus('');
        setError('');
        setConflict(null);
        setProcessing(true);
        router.patch(
            `/erp/crm/funil/oportunidades/${card.id}/etapa`,
            { stage_id: to.id, loss_reason: lossReason ?? null },
            {
                preserveScroll: true,
                preserveState: true,
                onSuccess: () => {
                    if (lossDialog.current?.open) lossDialog.current.close();
                    setStatus(text.moved(card.title, to.name));
                    // The card's heading in its new column, or the column itself when a filter hides it.
                    focusAfterRender([`opportunity-${card.id}`, `funnel-stage-${to.id}`]);
                },
                onError: (errors) => {
                    setError(Object.values(errors).join(' '));
                    if (lossDialog.current?.open) reasonControl.current?.focus();
                    else focusAfterRender([`move-${card.id}-submit`, `move-${card.id}`]);
                },
                onHttpException: (response) => {
                    const report = response.status === 409 ? readConflictBlock(response.data) : null;
                    if (!report) return;
                    setConflict({ cardId: card.id, report });
                    focusAfterRender([`conflict-${card.id}`]);
                    return false;
                },
                onFinish: () => setProcessing(false),
            },
        );
    }

    function requestMove(card: Card, to: Stage) {
        if (processing) return;
        if (to.kind === 'lost') {
            setLoss({ card, to });
            setReason('');
            setError('');
            lossDialog.current?.showModal();
            reasonControl.current?.focus();
        } else {
            move(card, to);
        }
    }

    function submitLoss(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        if (loss && reason && !processing) move(loss.card, loss.to, reason);
    }

    return (
        <ErpLayout firmName={firm.name} title={text.title}>
            <Head title={text.title} />
            <div className="space-y-5">
                <div className="grid max-w-2xl gap-3 sm:grid-cols-2" role="group" aria-label={text.filters}>
                    <CrmField id="funnel-member" label={text.responsible}>
                        <select
                            id="funnel-member"
                            className={crmField}
                            value={member}
                            onChange={(event) => setMember(event.target.value)}
                        >
                            <option value="">{text.allMembers}</option>
                            <option value="unassigned">{text.unassigned}</option>
                            {members.map(({ id, name }) => (
                                <option key={id} value={id}>
                                    {name}
                                </option>
                            ))}
                        </select>
                    </CrmField>
                    <CrmField id="funnel-area" label={text.practiceArea}>
                        <select
                            id="funnel-area"
                            className={crmField}
                            value={area}
                            onChange={(event) => setArea(event.target.value)}
                        >
                            <option value="">{text.allAreas}</option>
                            {Object.entries(practiceAreas).map(([key, label]) => (
                                <option key={key} value={key}>
                                    {label}
                                </option>
                            ))}
                        </select>
                    </CrmField>
                </div>
                {can_manage_proposal_settings && (
                    <nav aria-label={proposalText.title} className="flex flex-wrap gap-4 text-sm">
                        <Link href="/erp/crm/propostas/modelos" className="underline underline-offset-2">
                            {proposalText.templates}
                        </Link>
                        <Link href="/erp/crm/propostas/tabela-seccional" className="underline underline-offset-2">
                            {proposalText.feeTable}
                        </Link>
                    </nav>
                )}
                {can_manage_stages && <FunnelStages stages={stages} />}
                {error && !loss && (
                    <p role="alert" className="text-sm text-red-700">
                        {error}
                    </p>
                )}
                <p role="status" className={status ? 'text-sm text-slate-700' : 'sr-only'}>
                    {status}
                </p>
                <div role="alert">
                    {pendingItems.length > 0 && (
                        <div className="rounded-lg border border-amber-500 bg-amber-50 p-3 text-sm text-amber-950">
                            <p className="font-semibold">{checklistText.winWarning}</p>
                            <ul className="list-disc pl-5 [overflow-wrap:anywhere]">
                                {pendingItems.map((item) => (
                                    <li key={item.id}>
                                        {item.checklist} · {item.label}
                                    </li>
                                ))}
                            </ul>
                        </div>
                    )}
                </div>
                <section aria-label={text.board} className="relative overflow-x-auto px-1 pb-4">
                    <div className="flex min-w-max items-start gap-3">
                        {stages.map((stage) => {
                            const cards = byStage.get(stage.id) ?? [];
                            const older = olderByStage.get(stage.id) ?? 0;
                            const dragFrom = dragged && stages.find((entry) => entry.id === dragged.stage_id);
                            const acceptsDrop = dragged && dragFrom && canMove(dragged, dragFrom, stage);
                            return (
                                <section
                                    key={stage.id}
                                    aria-labelledby={`funnel-stage-${stage.id}`}
                                    className={`w-60 space-y-3 rounded-xl border p-3 ${
                                        dropTarget === stage.id
                                            ? 'border-sky-700 bg-sky-100'
                                            : 'border-slate-200 bg-slate-100'
                                    }`}
                                    onDragOver={(event) => {
                                        if (!acceptsDrop) return;
                                        event.preventDefault();
                                        event.dataTransfer.dropEffect = 'move';
                                        setDropTarget(stage.id);
                                    }}
                                    onDragLeave={(event) => {
                                        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
                                            setDropTarget(null);
                                        }
                                    }}
                                    onDrop={(event) => {
                                        event.preventDefault();
                                        if (acceptsDrop && dragged) requestMove(dragged, stage);
                                        setDragged(null);
                                        setDropTarget(null);
                                    }}
                                >
                                    <h2
                                        id={`funnel-stage-${stage.id}`}
                                        tabIndex={-1}
                                        className="flex items-start justify-between gap-2 text-sm font-semibold"
                                    >
                                        <span className="[overflow-wrap:anywhere]">{stage.name}</span>
                                        <span className="rounded-full bg-white px-2 text-slate-700">
                                            {cards.length}
                                        </span>
                                    </h2>
                                    {stage.kind !== 'open' && (
                                        <p className="text-xs text-slate-700">
                                            {text.recentOutcomes(recent_outcome_days)}
                                            {older > 0 && ` ${text.olderOutcomes(older)}`}
                                        </p>
                                    )}
                                    {cards.length === 0 && <p className="text-sm text-slate-700">{text.noCards}</p>}
                                    <ul className="space-y-3">
                                        {cards.map((card) => {
                                            const targets = stages.filter((to) => canMove(card, stage, to));
                                            return (
                                                <li
                                                    key={card.id}
                                                    className="space-y-3 rounded-lg border border-slate-200 bg-white p-3 text-sm shadow-sm [overflow-wrap:anywhere]"
                                                >
                                                    <div className="flex items-start justify-between gap-2">
                                                        <h3
                                                            tabIndex={-1}
                                                            id={`opportunity-${card.id}`}
                                                            className="font-semibold text-slate-900"
                                                        >
                                                            {card.title}
                                                        </h3>
                                                        {targets.length > 0 && !processing && (
                                                            <span
                                                                aria-hidden="true"
                                                                title={text.drag}
                                                                className="cursor-grab px-1 text-slate-600 select-none active:cursor-grabbing"
                                                                draggable
                                                                onDragStart={(event) => {
                                                                    event.dataTransfer.effectAllowed = 'move';
                                                                    event.dataTransfer.setData(
                                                                        'text/plain',
                                                                        String(card.id),
                                                                    );
                                                                    setDragged(card);
                                                                }}
                                                                onDragEnd={() => {
                                                                    setDragged(null);
                                                                    setDropTarget(null);
                                                                }}
                                                            >
                                                                ⠿
                                                            </span>
                                                        )}
                                                    </div>
                                                    <Link
                                                        href={`/erp/crm/contacts/${card.contact_id}`}
                                                        className="text-slate-800 underline underline-offset-2"
                                                    >
                                                        {card.contact_name}
                                                    </Link>
                                                    <Link
                                                        href={`/erp/crm/oportunidades/${card.id}/propostas`}
                                                        aria-label={`${proposalText.title} · ${card.title} · ${card.contact_name}`}
                                                        className="block font-medium text-slate-800 underline underline-offset-2"
                                                    >
                                                        {proposalText.title}
                                                    </Link>
                                                    <dl className="space-y-1 text-slate-700">
                                                        <div className="flex flex-wrap items-baseline gap-x-1">
                                                            <dt className="sr-only">{text.practiceArea}</dt>
                                                            <dd className="rounded bg-slate-100 px-2">
                                                                {practiceAreas[card.practice_area]}
                                                            </dd>
                                                        </div>
                                                        <div>
                                                            <dt className="sr-only">{text.responsible}</dt>
                                                            <dd>{card.responsible_name ?? text.unassigned}</dd>
                                                        </div>
                                                        {card.next_follow_up_on && (
                                                            <div>
                                                                <dt className="sr-only">{followUpText.section}</dt>
                                                                <dd
                                                                    className={
                                                                        card.follow_up_due
                                                                            ? 'font-medium text-amber-900'
                                                                            : undefined
                                                                    }
                                                                >
                                                                    {card.follow_up_due
                                                                        ? followUpText.dueBadge
                                                                        : followUpText.next(
                                                                              formatIsoDateBR(card.next_follow_up_on),
                                                                          )}
                                                                </dd>
                                                            </div>
                                                        )}
                                                        {card.required_checklist_pending_count > 0 && (
                                                            <div>
                                                                <dt className="sr-only">{checklistText.checklists}</dt>
                                                                <dd className="inline-block rounded bg-amber-50 px-2 font-medium text-amber-950">
                                                                    {checklistText.requiredPending(
                                                                        card.required_checklist_pending_count,
                                                                    )}
                                                                </dd>
                                                            </div>
                                                        )}
                                                    </dl>
                                                    <p className="text-xs text-slate-600">
                                                        {text.age(Math.max(0, card.age_days))}
                                                    </p>
                                                    {conflict?.cardId === card.id && (
                                                        <div id={`conflict-${card.id}`} tabIndex={-1}>
                                                            <ConflictResults
                                                                report={conflict.report}
                                                                message={conflict.report.message}
                                                            />
                                                        </div>
                                                    )}
                                                    {can_manage_conflicts && (
                                                        <OpportunityConflicts
                                                            opportunityId={card.id}
                                                            title={`${card.title} · ${card.contact_name}`}
                                                            onChecked={() =>
                                                                setConflict((current) =>
                                                                    current?.cardId === card.id ? null : current,
                                                                )
                                                            }
                                                        />
                                                    )}
                                                    {targets.length > 0 && (
                                                        <form
                                                            className="space-y-2"
                                                            onSubmit={(event) => {
                                                                event.preventDefault();
                                                                const id = new FormData(event.currentTarget).get(
                                                                    'destination',
                                                                );
                                                                const to = targets.find(
                                                                    (target) => String(target.id) === id,
                                                                );
                                                                if (to) requestMove(card, to);
                                                            }}
                                                        >
                                                            <div className="space-y-1">
                                                                <label
                                                                    htmlFor={`move-${card.id}`}
                                                                    className="block text-xs font-medium"
                                                                >
                                                                    {text.moveTo}
                                                                    <span className="sr-only">
                                                                        {' '}
                                                                        {card.title} · {card.contact_name}
                                                                    </span>
                                                                </label>
                                                                <select
                                                                    id={`move-${card.id}`}
                                                                    name="destination"
                                                                    className={`${crmField} px-2`}
                                                                    defaultValue=""
                                                                    required
                                                                >
                                                                    <option value="" disabled>
                                                                        {text.moveTo}
                                                                    </option>
                                                                    {targets.map((to) => (
                                                                        <option key={to.id} value={to.id}>
                                                                            {to.name}
                                                                        </option>
                                                                    ))}
                                                                </select>
                                                            </div>
                                                            <button
                                                                type="submit"
                                                                id={`move-${card.id}-submit`}
                                                                className={`${crmButton} px-2`}
                                                                {...busyProps(processing)}
                                                            >
                                                                {text.move}
                                                            </button>
                                                        </form>
                                                    )}
                                                </li>
                                            );
                                        })}
                                    </ul>
                                </section>
                            );
                        })}
                    </div>
                </section>
            </div>
            <dialog
                ref={lossDialog}
                aria-labelledby="funnel-loss-heading"
                className="m-auto w-[calc(100%-2rem)] max-w-md rounded-xl p-6 overscroll-contain shadow-xl backdrop:overflow-hidden backdrop:overscroll-contain backdrop:bg-slate-900/60"
                onClose={() => {
                    setLoss(null);
                    setError('');
                }}
            >
                <h2 id="funnel-loss-heading" className="text-lg font-semibold">
                    {text.markLost}
                </h2>
                <p className="mt-1 text-sm text-slate-700 [overflow-wrap:anywhere]">
                    {loss?.card.title} · {loss?.card.contact_name}
                </p>
                <form onSubmit={submitLoss} className="mt-4 space-y-4">
                    <CrmField id="funnel-loss-reason" label={text.lossReason} error={error || undefined}>
                        <select
                            id="funnel-loss-reason"
                            ref={reasonControl}
                            className={crmField}
                            value={reason}
                            required
                            aria-invalid={Boolean(error)}
                            aria-describedby={error ? 'funnel-loss-reason-error' : undefined}
                            onChange={(event) => setReason(event.target.value)}
                        >
                            <option value="" disabled>
                                {text.selectReason}
                            </option>
                            {Object.entries(lossReasons).map(([value, label]) => (
                                <option key={value} value={value}>
                                    {label}
                                </option>
                            ))}
                        </select>
                    </CrmField>
                    <div className="flex flex-wrap items-center gap-4">
                        <button type="submit" className={crmButton} {...busyProps(processing)}>
                            {processing ? text.moving : text.markLost}
                        </button>
                        <button
                            type="button"
                            className="text-sm underline underline-offset-2"
                            onClick={() => lossDialog.current?.close()}
                        >
                            {text.cancel}
                        </button>
                    </div>
                </form>
            </dialog>
        </ErpLayout>
    );
}
