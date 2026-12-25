import { useHttp } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { caseConflictText } from '../../../i18n/cases';
import { conflictText } from '../../../i18n/crm';
import { useClearance } from '../../crm/useClearance';
import type { Report } from '../../crm/useConflictEditor';

/** The outcome of the last check. `null`: nobody checked the case, which is not "no conflict". */
export type ConflictStatus = 'clear' | 'partial' | 'possible' | 'incomplete' | 'released' | null;

interface CaseConflictState {
    status: ConflictStatus;
    /** `null` when the case names neither a client nor an opposing party. */
    report: Report | null;
}

function failedCheck(status: number) {
    return status === 403 ? conflictText.forbidden : conflictText.failed;
}

type Checking = ReturnType<typeof useHttp<Record<string, never>, CaseConflictState>>;

function runCheck(
    checking: Checking,
    root: string,
    onSuccess: (response: CaseConflictState) => void,
    setError: (message: string) => void,
) {
    if (checking.processing) return;
    setError('');
    const options = {
        onSuccess,
        onHttpException: ({ status }: { status: number }) => setError(failedCheck(status)),
        onNetworkError: () => setError(conflictText.failed),
    };
    void checking.post(`${root}/verificacoes-de-conflito`, options).catch(() => {});
}

/** The conflict check of one case. The matches are read only when somebody asks: they name other clients. */
export function useCaseConflicts(caseId: number, saved: ConflictStatus, clientMerged = false) {
    const root = `/erp/juridico/cases/${caseId}`;
    const checking = useHttp<Record<string, never>, CaseConflictState>();
    const [state, setState] = useState<{ saved: ConflictStatus; checked: CaseConflictState } | null>(null);
    const [error, setError] = useState('');
    const checkButton = useRef<HTMLButtonElement>(null);
    // An edit of the case brings a new status, and what was checked before it says nothing any more.
    const checked = state?.saved === saved ? state.checked : null;
    const update = (response: CaseConflictState) => {
        setState({ saved, checked: response });
        setError(response.report ? '' : caseConflictText.nothingToCompare);
    };
    /** After a clearance or a mark: the new result, and the focus back on the check. */
    const onDecided = (response: CaseConflictState) => {
        update(response);
        requestAnimationFrame(() => checkButton.current?.focus());
    };
    const clearance = useClearance<CaseConflictState>(root, onDecided);
    return {
        status: checked ? checked.status : saved,
        /** The last check was about a client who was merged into another contact, and nobody checked again. */
        clientMerged: clientMerged && !checked,
        report: checked?.report ?? null,
        busy: checking.processing,
        error,
        check: () => runCheck(checking, root, update, setError),
        checkButton,
        clearance,
        root,
        onDecided,
    };
}

export type CaseConflictsModel = ReturnType<typeof useCaseConflicts>;
