import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type FormEvent, type RefObject, useEffect, useRef, useState } from 'react';
import {
    contactSources,
    type interactionDirections,
    type interactionKinds,
    interactionText as text,
} from '../../i18n/crm';

export type Kind = keyof typeof interactionKinds;
export type Direction = keyof typeof interactionDirections;

export interface InteractionMetadata {
    kind: Kind;
    occurred_at: string;
    author: string | null;
    channel?: string | null;
}

export interface VisibleInteraction extends InteractionMetadata {
    id: number;
    direction: Direction;
    summary: string | null;
    corrected: boolean;
    corrects_interaction_id: number | null;
    opportunity_id: number | null;
}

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

const initial: InteractionFormData = {
    kind: '',
    direction: '',
    occurred_at: '',
    summary: '',
    for_scheduling: false,
    corrects_interaction_id: null,
    opportunity_id: '',
};

export function interactionAuthor(entry: InteractionMetadata) {
    return entry.author ?? (entry.channel ? contactSources[entry.channel] : null);
}

/** Whether the chosen kind/direction is an outgoing e-mail or call (scheduling contact). */
export function isScheduling(data: InteractionFormData) {
    return (data.kind === 'email' || data.kind === 'ligacao') && data.direction === 'saida';
}

type LogOptions = {
    contactId: number;
    opportunities: { id: number; title: string }[];
    requireOpportunity: boolean;
};

function focusFirstInvalid(
    formHeading: RefObject<HTMLHeadingElement | null>,
    errorSummary: RefObject<HTMLElement | null>,
) {
    requestAnimationFrame(() => {
        const invalid = formHeading.current?.closest('form')?.querySelector<HTMLElement>('[aria-invalid="true"]');
        (invalid ?? errorSummary.current)?.focus();
    });
}

function usePreselectOpportunity(form: InteractionLogForm, { opportunities, requireOpportunity }: LogOptions) {
    // A required select has no empty option, so the first assisted opportunity is preselected.
    useEffect(() => {
        if (requireOpportunity && !form.data.opportunity_id && opportunities.length > 0) {
            form.setData('opportunity_id', String(opportunities[0].id));
        }
    }, [requireOpportunity, opportunities, form]);
}

type PostContext = {
    form: InteractionLogForm;
    contactId: number;
    correction: VisibleInteraction | null;
    setCorrection: (entry: VisibleInteraction | null) => void;
    setStatus: (status: string) => void;
    formHeading: RefObject<HTMLHeadingElement | null>;
    errorSummary: RefObject<HTMLElement | null>;
};

function postInteraction(event: FormEvent<HTMLFormElement>, context: PostContext) {
    const { form, correction } = context;
    event.preventDefault();
    context.setStatus('');
    const scheduling = isScheduling(form.data);
    form.transform((data) => ({
        ...data,
        for_scheduling: scheduling && data.for_scheduling,
        opportunity_id: data.opportunity_id ? Number(data.opportunity_id) : null,
    }));
    form.post(`/erp/crm/contacts/${context.contactId}/interactions`, {
        preserveScroll: true,
        onSuccess: () => {
            form.resetAndClearErrors();
            context.setStatus(correction ? text.correctionSaved : text.saved);
            context.setCorrection(null);
        },
        onError: () => focusFirstInvalid(context.formHeading, context.errorSummary),
    });
}

/** Form state, correction flow, submit and focus management for the interaction timeline. */
export function useInteractionLog(options: LogOptions) {
    const form = useForm(initial);
    usePreselectOpportunity(form, options);
    const [correction, setCorrection] = useState<VisibleInteraction | null>(null);
    const [status, setStatus] = useState('');
    const errorSummary = useRef<HTMLParagraphElement>(null);
    const correctionButton = useRef<HTMLButtonElement>(null);
    const formHeading = useRef<HTMLHeadingElement>(null);

    useEffect(() => {
        if (correction || status) formHeading.current?.focus();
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

    const submit = (event: FormEvent<HTMLFormElement>) =>
        postInteraction(event, {
            form,
            contactId: options.contactId,
            correction,
            setCorrection,
            setStatus,
            formHeading,
            errorSummary,
        });

    return { form, correction, status, errorSummary, formHeading, beginCorrection, cancelCorrection, submit };
}

export type InteractionLog = ReturnType<typeof useInteractionLog>;
