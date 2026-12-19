import { Head, usePage } from '@inertiajs/react';

import {
    type DeadlineDetail,
    DeadlineSummary,
    WorkflowSteps,
} from '../../../../components/deadlines/show/DeadlineSummary';
import { ProofsTable, type ProofRow } from '../../../../components/deadlines/show/ProofsTable';
import { AssignForm, CheckSection, FilingForm, StartForm } from '../../../../components/deadlines/show/WorkflowForms';
import { BackLink, FlashStatus, Notice, SectionCard } from '../../../../components/deadlines/surface';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Abilities {
    assign: boolean;
    start: boolean;
    file: boolean;
    check: boolean;
    is_filer: boolean;
}

interface Props {
    firm: { id: number; name: string };
    deadline: DeadlineDetail;
    proofs: ProofRow[];
    assignable: { id: number; name: string }[];
    abilities: Abilities;
    today: string;
    warning: string | null;
    max_proof_kilobytes: number;
}

function Notices({ warning }: { warning: string | null }) {
    const workflowError = usePage<{ errors?: Record<string, string> }>().props.errors?.workflow;
    return (
        <>
            <FlashStatus />
            {warning && (
                <Notice tone="warning" role="alert" className="mb-4">
                    {warning}
                </Notice>
            )}
            {workflowError && (
                <Notice tone="danger" role="alert" className="mb-4">
                    {workflowError}
                </Notice>
            )}
        </>
    );
}

function WorkflowActions({ deadline, assignable, abilities, max_proof_kilobytes }: Props) {
    const base = `/erp/juridico/prazos/${deadline.id}`;
    return (
        <div className="grid gap-6 lg:grid-cols-2">
            {abilities.assign && <AssignForm base={base} assigneeId={deadline.assignee_id} assignable={assignable} />}
            {abilities.start && <StartForm base={base} />}
            {abilities.file && <FilingForm base={base} maxProofKilobytes={max_proof_kilobytes} />}
            {deadline.workflow_status === 'filed' && abilities.is_filer && (
                <Notice tone="info" role="note" className="p-6">
                    Você registrou este protocolo. A conferência (dupla checagem) deve ser feita por outra pessoa.
                </Notice>
            )}
            {abilities.check && <CheckSection base={base} />}
        </div>
    );
}

export default function DeadlineShow(props: Props) {
    const { firm, deadline, proofs, warning } = props;
    return (
        <ErpLayout firmName={firm.name} title="Prazo">
            <Head title={`${deadline.title} — Prazo — ActaZ`} />
            <BackLink href="/erp/juridico/prazos">← Voltar para Prazos</BackLink>
            <Notices warning={warning} />

            <DeadlineSummary deadline={deadline} />
            <WorkflowSteps deadline={deadline} />
            <WorkflowActions {...props} />

            <SectionCard id="proofs-title" title="Comprovantes de protocolo" className="mt-6">
                <ProofsTable proofs={proofs} />
            </SectionCard>
        </ErpLayout>
    );
}
