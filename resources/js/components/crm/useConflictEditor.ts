import { useHttp } from '@inertiajs/react';
import { type FormEvent, useId, useRef, useState } from 'react';
import { conflictText as text } from '../../i18n/crm';
import { useClearance } from './useClearance';

export interface Party {
    id: number;
    name: string;
    has_document: boolean;
}

/** A row without a name: the reader may not see the case or the intake, or sees it only in the check itself. */
export type RestrictedSource = 'restricted_case' | 'restricted_crm' | 'withheld_case';

export interface Hit {
    kind: 'document' | 'exact_name' | 'similar_name' | null;
    source:
        | 'client'
        | 'lead'
        | 'lead_opponent'
        | 'case_client'
        | 'case_opponent'
        | 'former_lead_record'
        | 'former_client_record'
        | RestrictedSource;
    /** Whose name matched. Empty for a restricted row, like all that follows but `group`. */
    side: 'contact' | 'opposing_party' | null;
    name: string;
    /** The same for all rows of one person. */
    group: number;
    case_id: number | null;
    title: string | null;
    number: string | null;
    contact_id: number | null;
    /** Whose opportunity names the person as the opposing party. */
    contact_name: string | null;
    record_id: number | null;
    cleared: boolean;
    /** The names of the row that the reader may mark as frequent. */
    markable?: string[];
}

export interface Report {
    hits: Hit[];
    snapshot: string;
    unresolved: boolean;
    similar_names_available: boolean;
    can_clear: boolean;
    message: string | null;
    /** A stored name or number that could not be read was left out. */
    unreadable_record?: boolean;
    /** The opposing party of the case is no name, for example "-". */
    unnamed_party?: boolean;
    /** The frequent opposing parties that the subject names, with the cases that gave no warning. */
    frequent?: { name: string; cases: number }[];
}

export interface ConflictState {
    parties: Party[];
    report: Report | null;
    editable: boolean;
}

function useEditorState(opportunityId: number) {
    const prefix = useId();
    const root = `/erp/crm/funil/oportunidades/${opportunityId}`;
    const actions = useHttp<Record<string, never>, ConflictState>();
    const add = useHttp<{ party_name: string; document: string }, ConflictState>({ party_name: '', document: '' });
    const [state, setState] = useState<ConflictState | null>(null);
    const [error, setError] = useState('');
    const [checking, setChecking] = useState(false);
    const checkButton = useRef<HTMLButtonElement>(null);
    const busy = actions.processing || add.processing;
    return {
        prefix,
        root,
        partyPath: `${root}/partes-contrarias`,
        actions,
        add,
        busy,
        state,
        setState,
        error,
        setError,
        checking,
        setChecking,
        checkButton,
    };
}

type EditorState = ReturnType<typeof useEditorState>;

function partyHandlers(s: EditorState, onChecked?: () => void) {
    const update = (response: ConflictState) => {
        s.setState(response);
        onChecked?.();
    };
    const onPartyError = ({ status }: { status: number }) => {
        if (status !== 409) return s.setError(text.failed);
        s.setState((current) => current && { ...current, editable: false });
        s.setError(text.reopenParties);
    };
    const act = (method: 'post' | 'delete', path: string) => {
        if (s.busy) return;
        s.setError('');
        s.setChecking(method === 'post');
        const onSuccess = (response: ConflictState) => {
            if (method === 'delete') requestAnimationFrame(() => s.checkButton.current?.focus());
            update(response);
        };
        const options = {
            onSuccess,
            onHttpException: onPartyError,
            onNetworkError: () => s.setError(text.failed),
            onFinish: () => s.setChecking(false),
        };
        void s.actions.submit(method, path, options).catch(() => {});
    };
    return { update, onPartyError, act };
}

function addPartyHandler(s: EditorState, handlers: ReturnType<typeof partyHandlers>) {
    return (event: FormEvent<HTMLFormElement>, done: () => void) => {
        event.preventDefault();
        if (s.busy) return;
        s.setError('');
        const onSuccess = (response: ConflictState) => {
            s.add.resetAndClearErrors();
            handlers.update(response);
            done();
        };
        const options = {
            onSuccess,
            onHttpException: handlers.onPartyError,
            onNetworkError: () => s.setError(text.failed),
        };
        void s.add.post(s.partyPath, options).catch(() => {});
    };
}

/** Opposing parties, conflict check and clearance for one opportunity (loaded when it is opened). */
export function useConflictEditor(opportunityId: number, onChecked?: () => void) {
    const s = useEditorState(opportunityId);
    const handlers = partyHandlers(s, onChecked);
    // Only the expanded editor requests party data.
    const initialized = useRef(false);
    function load(node: HTMLElement | null) {
        if (!node || initialized.current) return;
        initialized.current = true;
        void s.actions.get(s.partyPath, { onSuccess: s.setState }).catch(() => s.setError(text.failed));
    }
    /** After a clearance or a mark: the new result, and the focus back on the check. */
    const onDecided = (response: ConflictState) => {
        handlers.update(response);
        requestAnimationFrame(() => s.checkButton.current?.focus());
    };
    const check = () => handlers.act('post', `${s.root}/verificacoes-de-conflito`);
    return {
        ...s,
        ...handlers,
        clearance: useClearance<ConflictState>(s.root, onDecided),
        onDecided,
        load,
        check,
        addParty: addPartyHandler(s, handlers),
    };
}

export type ConflictEditorModel = ReturnType<typeof useConflictEditor>;
