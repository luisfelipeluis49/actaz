import { Head, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import { AssigneeCard } from '../../../../components/deadlines/show/AssigneeCard';
import { ChangeHistory } from '../../../../components/deadlines/show/ChangeHistory';
import { ChangeMenu } from '../../../../components/deadlines/show/ChangeMenu';
import type { ChangeRow, HandBasisOption } from '../../../../components/deadlines/show/changes';
import {
    DeadlineCalculation,
    DeadlineContext,
    DeadlineDates,
} from '../../../../components/deadlines/show/DeadlineSummary';
import { type Moved, MovedPublication } from '../../../../components/deadlines/show/MovedPublication';
import { NextStep } from '../../../../components/deadlines/show/NextStep';
import { PendingDecisions } from '../../../../components/deadlines/show/PendingDecisions';
import { ProofList } from '../../../../components/deadlines/show/ProofList';
import { StepLine } from '../../../../components/deadlines/show/StepLine';
import type { Abilities, DeadlineDetail, PendingDecision, ProofRow } from '../../../../components/deadlines/show/types';
import { Notice } from '../../../../components/deadlines/surface';
import type { People } from '../../../../components/deadlines/useCasePeople';
import WorkflowStatusBadge from '../../../../components/deadlines/WorkflowStatusBadge';
import { Badge, Section } from '../../../../components/ui';
import ErpLayout from '../../../../layouts/ErpLayout';
import FlashToast from '../../../../components/FlashToast';

interface Props {
    firm: { id: number; name: string };
    deadline: DeadlineDetail;
    proofs: ProofRow[];
    changes: ChangeRow[];
    pending: PendingDecision[];
    moved_publication: Moved | null;
    hand_bases: HandBasisOption[];
    assignable: People;
    abilities: Abilities;
    today: string;
    warning: string | null;
    max_proof_kilobytes: number;
}

function Notices({ warning, deadline, abilities }: Pick<Props, 'warning' | 'deadline' | 'abilities'>) {
    const workflowError = usePage<{ errors?: Record<string, string> }>().props.errors?.workflow;
    return (
        <>
            <FlashToast />
            {warning && (
                <Notice tone="warning" role="alert">
                    {warning}
                </Notice>
            )}
            {workflowError && (
                <Notice tone="danger" role="alert">
                    {workflowError}
                </Notice>
            )}
            {deadline.workflow_status === 'filed' && abilities.is_filer && (
                <Notice tone="info" role="note">
                    Você registrou este protocolo. A conferência (dupla checagem) deve ser feita por outra pessoa.
                </Notice>
            )}
        </>
    );
}

/** Under the title: where the deadline stands and which case it belongs to. */
function Standing({ deadline }: Pick<Props, 'deadline'>) {
    return (
        <div className="flex max-w-[30rem] items-start gap-3 min-[1400px]:max-w-none">
            {deadline.cancelled_on ? (
                <Badge>Cancelado</Badge>
            ) : (
                <WorkflowStatusBadge status={deadline.workflow_status} />
            )}
            <DeadlineContext deadline={deadline} />
        </div>
    );
}

type DetailsProps = Pick<Props, 'deadline' | 'proofs' | 'changes'> & { children: ReactNode };

function Details({ deadline, proofs, changes, children }: DetailsProps) {
    return (
        <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1fr)_20rem]">
            <div className="space-y-5">
                <DeadlineDates deadline={deadline} />
                {deadline.calculation && <DeadlineCalculation calculation={deadline.calculation} />}
                {changes.length > 0 && (
                    <Section title="Histórico de alterações">
                        <ChangeHistory changes={changes} />
                    </Section>
                )}
                <Section title="Comprovantes de protocolo">
                    <ProofList proofs={proofs} />
                </Section>
            </div>
            <div className="xl:sticky xl:top-20">{children}</div>
        </div>
    );
}

export default function DeadlineShow(props: Props) {
    const { firm, deadline, proofs, changes, pending, assignable, abilities, max_proof_kilobytes } = props;
    const [assigning, setAssigning] = useState(false);
    const nextStep = { deadline, proofs, changes, pending, abilities, maxProofKilobytes: max_proof_kilobytes };
    return (
        <ErpLayout
            firmName={firm.name}
            title={deadline.title}
            description={<Standing deadline={deadline} />}
            actions={
                <>
                    {abilities.change && <ChangeMenu deadline={deadline} bases={props.hand_bases} />}
                    <NextStep {...nextStep} onAssign={() => setAssigning(true)} />
                </>
            }
        >
            <Head title={`${deadline.title} — Prazo — ActaZ`} />
            <div className="space-y-5">
                <Notices {...props} />
                <MovedPublication deadline={deadline} moved={props.moved_publication} canChange={abilities.change} />
                <PendingDecisions deadline={deadline} pending={pending} />
                <StepLine status={deadline.workflow_status} cancelledOn={deadline.cancelled_on} />
                <Details deadline={deadline} proofs={proofs} changes={changes}>
                    <AssigneeCard
                        deadline={deadline}
                        people={assignable}
                        canAssign={abilities.assign}
                        open={assigning}
                        onOpenChange={setAssigning}
                    />
                </Details>
            </div>
        </ErpLayout>
    );
}
