import { useHttp } from '@inertiajs/react';
import { type FormEvent, useId, useRef, useState } from 'react';
import { conflictText as text } from '../../i18n/crm';

export interface Party {
    id: number;
    name: string;
    has_document: boolean;
}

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
        | 'sealed_case';
    name: string;
    case_id: number | null;
    cleared: boolean;
}

export interface Report {
    hits: Hit[];
    snapshot: string;
    unresolved: boolean;
    similar_names_available: boolean;
    can_clear: boolean;
    message: string | null;
}

export interface ConflictState {
    parties: Party[];
    report: Report | null;
    editable: boolean;
}

/** Message for a failed clearance: the server's 409 message, "result changed", forbidden or generic. */
function clearanceMessage(status: number, data: string) {
    if (status === 403) return text.forbidden;
    if (status !== 409) return text.failed;
    try {
        const message: unknown = JSON.parse(data)?.message;
        return typeof message === 'string' ? message : text.resultChanged;
    } catch {
        return text.resultChanged;
    }
}

function useEditorState(opportunityId: number) {
    const prefix = useId();
    const root = `/erp/crm/funil/oportunidades/${opportunityId}`;
    const actions = useHttp<Record<string, never>, ConflictState>();
    const add = useHttp<{ party_name: string; document: string }, ConflictState>({ party_name: '', document: '' });
    const release = useHttp<{ justification: string; snapshot: string }, ConflictState>({
        justification: '',
        snapshot: '',
    });
    const [state, setState] = useState<ConflictState | null>(null);
    const [error, setError] = useState('');
    const [clearanceError, setClearanceError] = useState('');
    const [checking, setChecking] = useState(false);
    /** Closes the clearance dialog once the server has recorded it. */
    const cleared = useRef<() => void>(() => undefined);
    const checkButton = useRef<HTMLButtonElement>(null);
    const justificationField = useRef<HTMLTextAreaElement>(null);
    const busy = actions.processing || add.processing || release.processing;
    return {
        prefix,
        root,
        partyPath: `${root}/partes-contrarias`,
        actions,
        add,
        release,
        busy,
        state,
        setState,
        error,
        setError,
        clearanceError,
        setClearanceError,
        checking,
        setChecking,
        cleared,
        checkButton,
        justificationField,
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

function clearanceHandlers(s: EditorState, update: (response: ConflictState) => void) {
    /** `snapshot`: the report the person has just read. The server refuses the clearance if it changed. */
    const startClearance = (snapshot: string, close: () => void) => {
        s.cleared.current = close;
        s.release.clearErrors();
        s.release.setData({ justification: '', snapshot });
        s.setClearanceError('');
    };
    const submitClearance = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        if (s.busy) return;
        s.setClearanceError('');
        const onSuccess = (response: ConflictState) => {
            s.cleared.current();
            update(response);
            requestAnimationFrame(() => s.checkButton.current?.focus());
        };
        void s.release
            .post(`${s.root}/liberacoes-de-conflito`, {
                onSuccess,
                onError: () => s.justificationField.current?.focus(),
                onHttpException: ({ status, data }) => s.setClearanceError(clearanceMessage(status, data)),
                onNetworkError: () => s.setClearanceError(text.failed),
            })
            .catch(() => {});
    };
    return { startClearance, submitClearance };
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
    const check = () => handlers.act('post', `${s.root}/verificacoes-de-conflito`);
    return {
        ...s,
        ...handlers,
        ...clearanceHandlers(s, handlers.update),
        load,
        check,
        addParty: addPartyHandler(s, handlers),
    };
}

export type ConflictEditorModel = ReturnType<typeof useConflictEditor>;
