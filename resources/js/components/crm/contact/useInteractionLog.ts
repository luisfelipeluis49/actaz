import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { interactionText as text } from '../../../i18n/crm-contact';
import { asLocalInput } from '../dates';
import { becomeLine } from '../flight';
import type { Direction, Kind, OpportunityOption, VisibleInteraction } from './interactions';

export interface InteractionFormData {
    kind: Kind | '';
    direction: Direction | '';
    occurred_at: string;
    summary: string;
    for_scheduling: boolean;
    corrects_interaction_id: number | null;
    opportunity_id: string;
}

export type InteractionLogForm = InertiaFormProps<InteractionFormData>;

/** Where the one form is: in its dialog, or in the line at the top of the history. */
export type FormPlace = 'dialog' | 'inline';

/** Names the form, wherever it is. */
export const INTERACTION_FORM = 'interaction-form';

type LogOptions = {
    contactId: number;
    opportunities: OpportunityOption[];
    /** Supervised members log only against an opportunity they assist (ADR 0032). */
    requireOpportunity: boolean;
    /** Runs once the server has the entry. */
    onSaved: () => void;
};

/** An outgoing e-mail or call may be a contact to make an appointment. */
export function isScheduling(data: InteractionFormData) {
    return (data.kind === 'email' || data.kind === 'ligacao') && data.direction === 'saida';
}

function blank({ opportunities, requireOpportunity }: LogOptions): InteractionFormData {
    return {
        kind: '',
        direction: '',
        occurred_at: asLocalInput(new Date()),
        summary: '',
        for_scheduling: false,
        corrects_interaction_id: null,
        // Only one to choose from is no guess; among several the person chooses.
        opportunity_id: requireOpportunity && opportunities.length === 1 ? String(opportunities[0].id) : '',
    };
}

const formNow = () => document.getElementById(INTERACTION_FORM);
const linesNow = () => [...document.querySelectorAll<HTMLElement>('[data-interaction]')];

function focusFirstInvalid() {
    requestAnimationFrame(() => {
        formNow()?.querySelector<HTMLElement>('[aria-invalid="true"], [data-error-summary]')?.focus();
    });
}

/** The line that was not there before the save. */
function newLine(known: Set<string | undefined>): HTMLElement | null {
    return linesNow().find((line) => !known.has(line.dataset.interaction)) ?? null;
}

/** What the server is told: a linked opportunity as a number, scheduling only where it applies. */
const asSent = (data: InteractionFormData) => ({
    ...data,
    for_scheduling: isScheduling(data) && data.for_scheduling,
    opportunity_id: data.opportunity_id ? Number(data.opportunity_id) : null,
});

function useFormPlace(options: LogOptions) {
    const form = useForm(blank(options));
    const [place, setPlace] = useState<FormPlace | null>(null);
    const [correction, setCorrection] = useState<VisibleInteraction | null>(null);
    const [status, setStatus] = useState('');
    function start(where: FormPlace, data: InteractionFormData, corrected: VisibleInteraction | null = null) {
        form.clearErrors();
        form.setData(data);
        setCorrection(corrected);
        setStatus('');
        setPlace(where);
    }
    return { form, place, setPlace, correction, status, setStatus, start };
}

/** The one form of the page for interactions and their corrections: where it is, what it holds, how it saves. */
export function useInteractionLog(options: LogOptions) {
    const { form, place, setPlace, correction, status, setStatus, start } = useFormPlace(options);

    /** What was typed and not saved is still there when the form opens again. */
    function open(where: FormPlace) {
        const kept = !correction && form.data.summary !== '';
        start(where, kept ? form.data : blank(options));
    }

    function correct(entry: VisibleInteraction) {
        const occurred_at = asLocalInput(new Date(entry.occurred_at));
        const data = { ...blank(options), occurred_at, summary: entry.summary ?? '' };
        start('dialog', { ...data, corrects_interaction_id: entry.id }, entry);
    }

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        setStatus('');
        const known = new Set(linesNow().map((line) => line.dataset.interaction));
        const onSuccess = () => {
            becomeLine(formNow(), newLine(known), () => setPlace(null));
            form.setData(blank(options));
            setStatus(correction ? text.correctionSaved : text.saved);
            options.onSaved();
        };
        const visit = { preserveScroll: true, preserveState: true, onSuccess, onError: focusFirstInvalid };
        form.transform(asSent);
        form.post(`/erp/crm/contacts/${options.contactId}/interactions`, visit);
    }

    return { form, place, correction, status, open, close: () => setPlace(null), correct, submit };
}

export type InteractionLog = ReturnType<typeof useInteractionLog>;
