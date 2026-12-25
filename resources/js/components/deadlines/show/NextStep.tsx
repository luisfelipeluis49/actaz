import { router } from '@inertiajs/react';
import { useState } from 'react';

import type { WorkflowStatus } from '../../../i18n/deadlineWorkflow';
import { Button } from '../../ui';
import { WIDE } from '../FormDialog';
import type { ChangeRow } from './changes';
import { PendingDecisions } from './PendingDecisions';
import { CheckDialog, FilingDialog, ReturnDialog } from './StepDialogs';
import { type Abilities, type DeadlineDetail, deadlinePath, type PendingDecision, type ProofRow } from './types';

type Action = 'assign' | 'start' | 'file' | 'check';

/** The one thing that moves the deadline to its next step. */
const NEXT: Partial<Record<WorkflowStatus, { action: Action; label: string }>> = {
    triage: { action: 'assign', label: 'Atribuir responsável' },
    assigned: { action: 'start', label: 'Iniciar trabalho' },
    in_progress: { action: 'file', label: 'Registrar protocolo' },
    filed: { action: 'check', label: 'Conferir protocolo' },
};

function useStart(id: number) {
    const [starting, setStarting] = useState(false);
    const start = () =>
        router.post(
            `${deadlinePath(id)}/inicio`,
            {},
            { preserveScroll: true, onStart: () => setStarting(true), onFinish: () => setStarting(false) },
        );
    return { starting, start };
}

type NextStepProps = {
    deadline: DeadlineDetail;
    proofs: ProofRow[];
    changes: ChangeRow[];
    pending: PendingDecision[];
    abilities: Abilities;
    maxProofKilobytes: number;
    /** Assigning happens beside the current name, in the page. */
    onAssign: () => void;
};

/** The page's main button: whoever may take the next step sees it named, and its label turns as the work goes on. */
export function NextStep({ deadline, abilities, onAssign, ...props }: NextStepProps) {
    const [dialog, setDialog] = useState<'file' | 'check' | 'return' | null>(null);
    const { starting, start } = useStart(deadline.id);
    const next = NEXT[deadline.workflow_status];
    const take = { assign: onAssign, start, file: () => setDialog('file'), check: () => setDialog('check') };
    const shared = { base: deadlinePath(deadline.id), onClose: () => setDialog(null) };
    return (
        <>
            {abilities.check && (
                <Button variant="secondary" onClick={() => setDialog('return')}>
                    Devolver para correção
                </Button>
            )}
            {next && abilities[next.action] && (
                <Button loading={starting} onClick={take[next.action]}>
                    {next.label}
                </Button>
            )}
            {dialog === 'file' && <FilingDialog {...shared} maxProofKilobytes={props.maxProofKilobytes} />}
            {dialog === 'check' && (
                <CheckDialog
                    {...shared}
                    proof={props.proofs[0]}
                    changes={props.changes}
                    notice={<PendingDecisions deadline={deadline} pending={props.pending} className={WIDE} />}
                />
            )}
            {dialog === 'return' && <ReturnDialog {...shared} proof={props.proofs[0]} />}
        </>
    );
}
