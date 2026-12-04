import { Link, useForm } from '@inertiajs/react';
import { type FormEvent, useEffect, useRef, useState } from 'react';
import { formatTimestampBR } from '../../i18n/cases';
import {
    contactSources,
    crm,
    funnelText,
    interactionDirections,
    interactionKinds,
    interactionText as text,
} from '../../i18n/crm';
import { CrmField, crmButton, crmField } from './Fields';

type Kind = keyof typeof interactionKinds;
type Direction = keyof typeof interactionDirections;

interface InteractionMetadata {
    kind: Kind;
    occurred_at: string;
    author: string | null;
    channel?: string | null;
}

interface VisibleInteraction extends InteractionMetadata {
    id: number;
    direction: Direction;
    summary: string | null;
    corrected: boolean;
    corrects_interaction_id: number | null;
    opportunity_id: number | null;
}

export interface InteractionPage {
    data: (InteractionMetadata | VisibleInteraction)[];
    prev_page_url: string | null;
    next_page_url: string | null;
}

interface InteractionForm {
    kind: Kind | '';
    direction: Direction | '';
    occurred_at: string;
    summary: string;
    for_scheduling: boolean;
    corrects_interaction_id: number | null;
    opportunity_id: string;
}

const initial: InteractionForm = {
    kind: '',
    direction: '',
    occurred_at: '',
    summary: '',
    for_scheduling: false,
    corrects_interaction_id: null,
    opportunity_id: '',
};

export default function ContactInteractions({
    contactId,
    opportunities,
    page,
    canLog,
    legalAccess,
    requireOpportunity = false,
}: {
    contactId: number;
    opportunities: { id: number; title: string }[];
    page: InteractionPage;
    canLog: boolean;
    legalAccess: boolean;
    /** Supervised members log only against an opportunity they assist (ADR 0032). */
    requireOpportunity?: boolean;
}) {
    const form = useForm(initial);
    // A required select has no empty option, so the first assisted opportunity is preselected.
    useEffect(() => {
        if (requireOpportunity && !form.data.opportunity_id && opportunities.length > 0) {
            form.setData('opportunity_id', String(opportunities[0].id));
        }
    }, [requireOpportunity, opportunities, form]);
    const [correction, setCorrection] = useState<VisibleInteraction | null>(null);
    const [status, setStatus] = useState('');
    const errorSummary = useRef<HTMLParagraphElement>(null);
    const correctionButton = useRef<HTMLButtonElement>(null);
    const formHeading = useRef<HTMLHeadingElement>(null);
    const outboundContact = form.data.kind === 'email' || form.data.kind === 'ligacao';
    const scheduling = outboundContact && form.data.direction === 'saida';
    const kinds = Object.entries(interactionKinds).filter(
        ([kind]) => legalAccess || ['ligacao', 'email', 'agendamento', 'documentos'].includes(kind),
    );
    const directions = Object.entries(interactionDirections).filter(
        ([direction]) => legalAccess || !outboundContact || direction === 'saida',
    );

    useEffect(() => {
        if (correction || status) {
            formHeading.current?.focus();
        }
    }, [correction, status]);

    function beginCorrection(entry: VisibleInteraction, button: HTMLButtonElement) {
        correctionButton.current = button;
        form.clearErrors();
        setStatus('');
        setCorrection(entry);
        form.setData({ ...initial, corrects_interaction_id: entry.id });
    }

    function cancelCorrection() {
        setCorrection(null);
        form.resetAndClearErrors();
        correctionButton.current?.focus();
    }

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        setStatus('');
        form.transform((data) => ({
            ...data,
            for_scheduling: scheduling && data.for_scheduling,
            opportunity_id: data.opportunity_id ? Number(data.opportunity_id) : null,
        }));
        form.post(`/erp/crm/contacts/${contactId}/interactions`, {
            preserveScroll: true,
            onSuccess: () => {
                form.resetAndClearErrors();
                setStatus(correction ? text.correctionSaved : text.saved);
                setCorrection(null);
            },
            onError: () =>
                requestAnimationFrame(() => {
                    const invalid = formHeading.current
                        ?.closest('form')
                        ?.querySelector<HTMLElement>('[aria-invalid="true"]');
                    (invalid ?? errorSummary.current)?.focus();
                }),
        });
    }

    return (
        <section
            className="space-y-4 rounded-lg border border-slate-200 bg-white p-5 [overflow-wrap:anywhere]"
            aria-labelledby="interaction-timeline"
        >
            <h2 id="interaction-timeline" className="font-semibold">
                {text.timeline}
            </h2>
            {canLog && (
                <form
                    onSubmit={submit}
                    className="space-y-3 border-b border-slate-200 pb-4"
                    aria-labelledby="interaction-form"
                >
                    <h3 id="interaction-form" ref={formHeading} tabIndex={-1} className="text-sm font-semibold">
                        {correction ? text.saveCorrection : text.add}
                    </h3>
                    {correction && (
                        <p className="text-sm text-slate-700">
                            {interactionKinds[correction.kind]} · {formatTimestampBR(correction.occurred_at)} ·{' '}
                            {interactionAuthor(correction)}. {text.correctionHelp}
                        </p>
                    )}
                    {form.errors.corrects_interaction_id && (
                        <p ref={errorSummary} tabIndex={-1} className="text-sm text-red-700">
                            {form.errors.corrects_interaction_id}
                        </p>
                    )}
                    <p className="text-sm text-slate-700">{text.required}</p>
                    {!legalAccess && <p className="text-sm text-slate-700">{text.administrative}</p>}
                    {!correction && (
                        <div className="grid gap-3 sm:grid-cols-2">
                            <CrmField id="interaction-kind" label={crm.type} error={form.errors.kind}>
                                <select
                                    id="interaction-kind"
                                    required
                                    className={`${crmField} min-w-0`}
                                    value={form.data.kind}
                                    aria-invalid={Boolean(form.errors.kind)}
                                    aria-describedby={form.errors.kind ? 'interaction-kind-error' : undefined}
                                    onChange={(event) => {
                                        const kind = event.target.value as InteractionForm['kind'];
                                        const restrictedOutbound =
                                            !legalAccess && (kind === 'email' || kind === 'ligacao');
                                        form.setData({
                                            ...form.data,
                                            kind,
                                            direction: restrictedOutbound ? 'saida' : form.data.direction,
                                            for_scheduling: restrictedOutbound,
                                        });
                                    }}
                                >
                                    <option value="">{text.selectKind}</option>
                                    {kinds.map(([kind, label]) => (
                                        <option key={kind} value={kind}>
                                            {label}
                                        </option>
                                    ))}
                                </select>
                            </CrmField>
                            <CrmField id="interaction-direction" label={text.direction} error={form.errors.direction}>
                                <select
                                    id="interaction-direction"
                                    required
                                    className={`${crmField} min-w-0`}
                                    value={form.data.direction}
                                    aria-invalid={Boolean(form.errors.direction)}
                                    aria-describedby={form.errors.direction ? 'interaction-direction-error' : undefined}
                                    onChange={(event) =>
                                        form.setData('direction', event.target.value as InteractionForm['direction'])
                                    }
                                >
                                    <option value="" disabled>
                                        {text.selectDirection}
                                    </option>
                                    {directions.map(([direction, label]) => (
                                        <option key={direction} value={direction}>
                                            {label}
                                        </option>
                                    ))}
                                </select>
                            </CrmField>
                        </div>
                    )}
                    {!correction && opportunities.length > 0 && (
                        <CrmField
                            id="interaction-opportunity"
                            label={
                                requireOpportunity
                                    ? funnelText.interactionOpportunityRequired
                                    : funnelText.interactionOpportunity
                            }
                            error={form.errors.opportunity_id}
                        >
                            <select
                                id="interaction-opportunity"
                                className={`${crmField} min-w-0`}
                                value={form.data.opportunity_id}
                                required={requireOpportunity}
                                aria-invalid={Boolean(form.errors.opportunity_id)}
                                aria-describedby={
                                    form.errors.opportunity_id ? 'interaction-opportunity-error' : undefined
                                }
                                onChange={(event) => form.setData('opportunity_id', event.target.value)}
                            >
                                {!requireOpportunity && <option value="">{funnelText.noLinkedOpportunity}</option>}
                                {opportunities.map(({ id, title }) => (
                                    <option key={id} value={id}>
                                        {title}
                                    </option>
                                ))}
                            </select>
                        </CrmField>
                    )}
                    {scheduling && legalAccess && (
                        <label className="flex items-center gap-2 text-sm">
                            <input
                                type="checkbox"
                                checked={form.data.for_scheduling}
                                onChange={(event) => form.setData('for_scheduling', event.target.checked)}
                            />
                            {text.scheduling}
                        </label>
                    )}
                    <CrmField id="interaction-when" label={text.when} error={form.errors.occurred_at}>
                        <input
                            id="interaction-when"
                            type="datetime-local"
                            required
                            className={`${crmField} min-w-0`}
                            value={form.data.occurred_at}
                            aria-invalid={Boolean(form.errors.occurred_at)}
                            aria-describedby={form.errors.occurred_at ? 'interaction-when-error' : undefined}
                            onChange={(event) => form.setData('occurred_at', event.target.value)}
                        />
                    </CrmField>
                    <p id="interaction-privacy" className="text-sm text-slate-700">
                        {text.privacy}
                    </p>
                    <CrmField id="interaction-summary" label={text.summary} error={form.errors.summary}>
                        <textarea
                            id="interaction-summary"
                            rows={3}
                            required
                            maxLength={2000}
                            className={`${crmField} min-w-0`}
                            value={form.data.summary}
                            aria-invalid={Boolean(form.errors.summary)}
                            aria-describedby={
                                form.errors.summary
                                    ? 'interaction-privacy interaction-summary-error'
                                    : 'interaction-privacy'
                            }
                            onChange={(event) => form.setData('summary', event.target.value)}
                        />
                    </CrmField>
                    <div className="flex flex-wrap items-center gap-3">
                        <button className={crmButton} disabled={form.processing} type="submit">
                            {correction ? text.saveCorrection : text.add}
                        </button>
                        {correction && (
                            <button
                                type="button"
                                className="text-sm underline underline-offset-2"
                                onClick={cancelCorrection}
                            >
                                {text.cancelCorrection}
                            </button>
                        )}
                    </div>
                    <p role="status" className="text-sm text-slate-700">
                        {status}
                    </p>
                </form>
            )}
            {page.data.length === 0 ? (
                <p className="text-sm text-slate-700">{text.empty}</p>
            ) : (
                <ol className="divide-y divide-slate-200">
                    {page.data.map((entry, index) => {
                        const date = formatTimestampBR(entry.occurred_at);
                        const label = interactionKinds[entry.kind];
                        return (
                            <li
                                key={'id' in entry ? entry.id : `restricted-${index}`}
                                className="space-y-1 py-3 text-sm"
                            >
                                <p className="font-medium">{label}</p>
                                <p className="text-slate-700">
                                    <time dateTime={entry.occurred_at}>{date}</time> · {interactionAuthor(entry)}
                                </p>
                                {'id' in entry ? (
                                    <>
                                        <p className="text-slate-700">
                                            {interactionDirections[entry.direction]}
                                            {entry.corrects_interaction_id !== null && ` · ${text.correction}`}
                                            {entry.corrected && ` · ${text.corrected}`}
                                        </p>
                                        {entry.opportunity_id !== null && (
                                            <p className="text-slate-700">
                                                {funnelText.linkedOpportunity}:{' '}
                                                {opportunities.find(({ id }) => id === entry.opportunity_id)?.title}
                                            </p>
                                        )}
                                        <p className="whitespace-pre-wrap [overflow-wrap:anywhere]">
                                            {entry.summary ?? text.cleared}
                                        </p>
                                        {canLog && !entry.corrected && (
                                            <button
                                                type="button"
                                                className="py-1 text-sm underline underline-offset-2"
                                                aria-label={`${text.correct} ${label} · ${date}`}
                                                onClick={(event) => beginCorrection(entry, event.currentTarget)}
                                            >
                                                {text.correct}
                                            </button>
                                        )}
                                    </>
                                ) : (
                                    <p className="text-slate-700">{text.restricted}</p>
                                )}
                            </li>
                        );
                    })}
                </ol>
            )}
            {(page.prev_page_url || page.next_page_url) && (
                <nav aria-label={text.pagination} className="flex flex-wrap gap-4 text-sm underline underline-offset-2">
                    {page.prev_page_url && <Link href={page.prev_page_url}>{text.previous}</Link>}
                    {page.next_page_url && <Link href={page.next_page_url}>{text.next}</Link>}
                </nav>
            )}
        </section>
    );
}

function interactionAuthor(entry: InteractionMetadata) {
    return entry.author ?? (entry.channel ? contactSources[entry.channel] : null);
}
