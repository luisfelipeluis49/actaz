import { Link, useHttp } from '@inertiajs/react';
import { useId, useRef, useState } from 'react';
import { conflictText as text } from '../../i18n/crm';
import { CrmField, crmButton, crmField } from './Fields';

interface Party {
    id: number;
    name: string;
    has_document: boolean;
}

interface Hit {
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

interface Report {
    hits: Hit[];
    snapshot: string;
    unresolved: boolean;
    similar_names_available: boolean;
    can_clear: boolean;
    message: string | null;
}

interface ConflictState {
    parties: Party[];
    report: Report | null;
    editable: boolean;
}

export interface ConflictBlock extends Report {
    message: string;
}

export function readConflictBlock(data: unknown): ConflictBlock | null {
    if (typeof data !== 'object' || !data || !('hits' in data) || !Array.isArray(data.hits)) return null;
    return data as ConflictBlock;
}

export function ConflictResults({ report, message }: { report: Report; message?: string }) {
    const alert = message ?? report.message;
    return (
        <div className="space-y-2 text-sm">
            <div
                role={report.unresolved ? 'alert' : 'status'}
                className={
                    report.unresolved
                        ? 'space-y-2 rounded-lg border border-red-700 bg-red-50 p-3 text-red-950'
                        : 'space-y-2 text-slate-700'
                }
            >
                <p className="font-medium">
                    {alert ??
                        (report.unresolved ? text.possible : report.hits.length ? text.clearedStatus : text.noHits)}
                </p>
                {report.unresolved && !alert && <p>{text.review}</p>}
                {report.hits.length > 0 && (
                    <ul className="list-disc space-y-2 pl-5">
                        {report.hits.map(({ kind, source, name, case_id, cleared }, index) => (
                            <li key={index}>
                                {case_id ? (
                                    <Link
                                        href={`/erp/juridico/cases/${case_id}`}
                                        className="underline underline-offset-2"
                                    >
                                        {name}
                                    </Link>
                                ) : (
                                    name
                                )}
                                {source !== 'sealed_case' && (
                                    <span>
                                        {name && ' · '}
                                        {text[source]}
                                    </span>
                                )}
                                {kind && <span> · {kind === 'document' ? text.documentMatch : text[kind]}</span>}
                                {cleared && <span> · {text.cleared}</span>}
                            </li>
                        ))}
                    </ul>
                )}
            </div>
            {!report.similar_names_available && !report.message && (
                <p className="text-slate-700">{text.noSimilarity}</p>
            )}
        </div>
    );
}

export default function OpportunityConflicts({
    opportunityId,
    title,
    onChecked,
}: {
    opportunityId: number;
    title: string;
    onChecked?: () => void;
}) {
    const [open, setOpen] = useState(false);
    return (
        <details onToggle={(event) => setOpen(event.currentTarget.open)}>
            <summary className="min-h-8 cursor-pointer py-1 font-medium underline underline-offset-2">
                {text.details}
                <span className="sr-only"> · {title}</span>
            </summary>
            {open && <ConflictEditor opportunityId={opportunityId} onChecked={onChecked} />}
        </details>
    );
}

function ConflictEditor({ opportunityId, onChecked }: { opportunityId: number; onChecked?: () => void }) {
    const prefix = useId();
    const roleName = `${prefix}-name`;
    const documentId = `${prefix}-document`;
    const justificationId = `${prefix}-justification`;
    const root = `/erp/crm/funil/oportunidades/${opportunityId}`;
    const partyPath = `${root}/partes-contrarias`;
    const actions = useHttp<Record<string, never>, ConflictState>();
    const add = useHttp<{ party_name: string; document: string }, ConflictState>({ party_name: '', document: '' });
    const release = useHttp<{ justification: string; snapshot: string }, ConflictState>({
        justification: '',
        snapshot: '',
    });
    const [state, setState] = useState<ConflictState | null>(null);
    const [error, setError] = useState('');
    const [clearanceError, setClearanceError] = useState('');
    const dialog = useRef<HTMLDialogElement>(null);
    const checkButton = useRef<HTMLButtonElement>(null);
    const justificationField = useRef<HTMLTextAreaElement>(null);
    const busy = actions.processing || add.processing || release.processing;
    const report = state?.report;

    // Only the expanded editor requests party data.
    const initialized = useRef(false);
    function load(node: HTMLDivElement | null) {
        if (!node || initialized.current) return;
        initialized.current = true;
        void actions.get(partyPath, { onSuccess: setState }).catch(() => setError(text.failed));
    }

    function update(response: ConflictState) {
        setState(response);
        onChecked?.();
    }

    function onPartyError({ status }: { status: number }) {
        if (status !== 409) {
            setError(text.failed);
            return;
        }
        setState((current) => current && { ...current, editable: false });
        setError(text.reopenParties);
    }

    function act(method: 'post' | 'delete', path: string) {
        if (busy) return;
        setError('');
        void actions
            .submit(method, path, {
                onSuccess: (response) => {
                    if (method === 'delete') requestAnimationFrame(() => checkButton.current?.focus());
                    update(response);
                },
                onHttpException: onPartyError,
                onNetworkError: () => setError(text.failed),
            })
            .catch(() => {});
    }

    function openClearance() {
        if (!report) return;
        release.clearErrors();
        release.setData({ justification: '', snapshot: report.snapshot });
        setClearanceError('');
        dialog.current?.showModal();
        justificationField.current?.focus();
    }

    return (
        <div ref={load} className="space-y-3 pt-2 text-sm">
            {error && (
                <p role="alert" className="text-red-700">
                    {error}
                </p>
            )}
            {!state && !error && <p role="status">{text.loading}</p>}
            {state && (
                <>
                    {state.parties.length ? (
                        <ul className="space-y-2">
                            {state.parties.map((party) => (
                                <li key={party.id} className="flex flex-wrap items-baseline justify-between gap-x-2">
                                    <span>
                                        {party.name}
                                        {party.has_document && (
                                            <span className="block text-xs text-slate-700">{text.documentSaved}</span>
                                        )}
                                    </span>
                                    {state.editable && (
                                        <button
                                            type="button"
                                            className="min-h-8 underline underline-offset-2"
                                            aria-label={text.remove(party.name)}
                                            disabled={busy}
                                            onClick={() => act('delete', `${partyPath}/${party.id}`)}
                                        >
                                            {text.remove(party.name)}
                                        </button>
                                    )}
                                </li>
                            ))}
                        </ul>
                    ) : (
                        <p className="text-slate-700">{text.emptyParties}</p>
                    )}
                    {state.editable && (
                        <form
                            className="space-y-2"
                            onSubmit={(event) => {
                                event.preventDefault();
                                if (busy) return;
                                setError('');
                                void add
                                    .post(partyPath, {
                                        onSuccess: (response) => {
                                            add.resetAndClearErrors();
                                            update(response);
                                        },
                                        onHttpException: onPartyError,
                                        onNetworkError: () => setError(text.failed),
                                    })
                                    .catch(() => {});
                            }}
                        >
                            <CrmField id={roleName} label={text.name} error={add.errors.party_name}>
                                <input
                                    id={roleName}
                                    className={crmField}
                                    value={add.data.party_name}
                                    onChange={(e) => add.setData('party_name', e.target.value)}
                                    required
                                    maxLength={255}
                                    aria-invalid={Boolean(add.errors.party_name)}
                                    aria-describedby={add.errors.party_name ? `${roleName}-error` : undefined}
                                />
                            </CrmField>
                            <CrmField id={documentId} label={text.document} error={add.errors.document}>
                                <input
                                    id={documentId}
                                    className={crmField}
                                    value={add.data.document}
                                    onChange={(e) => add.setData('document', e.target.value)}
                                    maxLength={24}
                                    inputMode="numeric"
                                    autoComplete="off"
                                    aria-invalid={Boolean(add.errors.document)}
                                    aria-describedby={add.errors.document ? `${documentId}-error` : undefined}
                                />
                            </CrmField>
                            <div className="flex flex-wrap gap-2">
                                <button type="submit" className={crmButton} disabled={busy}>
                                    {text.add}
                                </button>
                            </div>
                        </form>
                    )}
                    <button
                        type="button"
                        className={crmButton}
                        ref={checkButton}
                        disabled={busy}
                        onClick={() => act('post', `${root}/verificacoes-de-conflito`)}
                    >
                        {text.check}
                    </button>
                    {report && <ConflictResults report={report} />}
                    {report?.unresolved && report.can_clear && (
                        <button type="button" className={crmButton} disabled={busy} onClick={openClearance}>
                            {text.release}
                        </button>
                    )}
                </>
            )}
            <dialog
                ref={dialog}
                aria-labelledby={`${prefix}-release-title`}
                className="m-auto w-[calc(100%-2rem)] max-w-md overflow-auto overscroll-contain rounded-xl border border-slate-300 bg-white p-5 text-slate-900 shadow-xl backdrop:overflow-hidden backdrop:bg-slate-900/60"
                onCancel={(event) => {
                    if (release.processing) event.preventDefault();
                }}
                onClose={() => release.resetAndClearErrors()}
            >
                <h1 id={`${prefix}-release-title`} className="mb-4 text-lg font-semibold">
                    {text.release}
                </h1>
                <form
                    className="space-y-3"
                    onSubmit={(event) => {
                        event.preventDefault();
                        if (busy) return;
                        setClearanceError('');
                        void release
                            .post(`${root}/liberacoes-de-conflito`, {
                                onSuccess: (response) => {
                                    dialog.current?.close();
                                    update(response);
                                    requestAnimationFrame(() => checkButton.current?.focus());
                                },
                                onError: () => justificationField.current?.focus(),
                                onHttpException: ({ status, data }) => {
                                    let message: unknown;
                                    if (status === 409) {
                                        try {
                                            message = JSON.parse(data)?.message;
                                        } catch {
                                            message = text.resultChanged;
                                        }
                                    }
                                    setClearanceError(
                                        status === 409
                                            ? typeof message === 'string'
                                                ? message
                                                : text.resultChanged
                                            : status === 403
                                              ? text.forbidden
                                              : text.failed,
                                    );
                                },
                                onNetworkError: () => setClearanceError(text.failed),
                            })
                            .catch(() => {});
                    }}
                >
                    <CrmField id={justificationId} label={text.justification} error={release.errors.justification}>
                        <p id={`${prefix}-help`} className="text-sm text-slate-700">
                            {text.justificationHelp}
                        </p>
                        <textarea
                            ref={justificationField}
                            id={justificationId}
                            className={crmField}
                            value={release.data.justification}
                            onChange={(e) => release.setData('justification', e.target.value)}
                            minLength={20}
                            maxLength={2000}
                            rows={4}
                            required
                            aria-invalid={Boolean(release.errors.justification)}
                            aria-describedby={[
                                `${prefix}-help`,
                                release.errors.justification && `${justificationId}-error`,
                            ]
                                .filter(Boolean)
                                .join(' ')}
                        />
                    </CrmField>
                    {clearanceError && (
                        <p role="alert" className="text-red-700">
                            {clearanceError}
                        </p>
                    )}
                    <div className="flex flex-wrap justify-end gap-2">
                        <button
                            type="button"
                            className="min-h-8 px-2 underline underline-offset-2"
                            disabled={busy}
                            onClick={() => dialog.current?.close()}
                        >
                            {text.cancel}
                        </button>
                        <button type="submit" className={crmButton} disabled={busy}>
                            {text.saveClearance}
                        </button>
                    </div>
                </form>
            </dialog>
        </div>
    );
}
