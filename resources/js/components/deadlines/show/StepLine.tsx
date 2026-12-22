import { useRef } from 'react';

import {
    WORKFLOW_STATUSES,
    workflowStatusLabels,
    workflowStepHints,
    type WorkflowStatus,
} from '../../../i18n/deadlineWorkflow';
import { Swap, Thumb, type ThumbTrail } from '../../motion';
import { cn } from '../../ui';
import { formatPlainDateBR } from '../calculation';

type Stage = 'done' | 'current' | 'ahead';

const STAGES: Record<Stage, { spoken: string; text: string }> = {
    done: { spoken: 'Etapa concluída: ', text: 'text-foreground' },
    current: { spoken: 'Etapa atual: ', text: 'text-success-emphasis' },
    ahead: { spoken: 'Próxima etapa: ', text: 'text-foreground-muted' },
};

function DoneIcon() {
    return (
        <svg
            viewBox="0 0 24 24"
            className="size-3.5 text-accent"
            fill="none"
            stroke="currentColor"
            strokeWidth="2.4"
            strokeLinecap="round"
            strokeLinejoin="round"
        >
            <path d="m5.5 12.6 4.2 4.2 8.8-9.4" />
        </svg>
    );
}

type StepProps = { status: WorkflowStatus; order: number; stage: Stage };

function StepLabel({ status, order, stage }: StepProps) {
    const { spoken, text } = STAGES[stage];
    return (
        <span className={cn('relative inline-flex items-center gap-2 transition-colors duration-300', text)}>
            <span aria-hidden="true" className="inline-flex tabular-nums opacity-80">
                <Swap value={stage === 'done'}>{stage === 'done' ? <DoneIcon /> : order}</Swap>
            </span>
            <span className="sr-only">{spoken}</span>
            {workflowStatusLabels[status]}
        </span>
    );
}

/** A step and the line that leads to the next one. */
function Step({ trail, ...step }: StepProps & { trail: ThumbTrail }) {
    const { stage } = step;
    return (
        <li
            aria-current={stage === 'current' ? 'step' : undefined}
            className={cn(
                "flex shrink-0 items-center gap-2 not-last:flex-1 not-last:after:h-px not-last:after:min-w-3 not-last:after:flex-1 not-last:after:transition-colors not-last:after:duration-500 not-last:after:content-['']",
                stage === 'done' ? 'not-last:after:bg-accent/50' : 'not-last:after:bg-border-strong/60',
            )}
        >
            <span className="relative inline-flex h-9 items-center px-3.5 text-[0.8125rem] font-medium whitespace-nowrap">
                {stage === 'current' && (
                    <Thumb
                        trail={trail}
                        className="absolute inset-0 rounded-pill bg-success-subtle ring-1 ring-accent/25 ring-inset"
                    />
                )}
                <StepLabel {...step} />
            </span>
        </li>
    );
}

/** The five steps of the work in one line. The mark slides along as the deadline moves on, or back. */
export function StepLine({ status, cancelledOn }: { status: WorkflowStatus; cancelledOn: string | null }) {
    const trail: ThumbTrail = useRef(null);
    const current = WORKFLOW_STATUSES.indexOf(status);
    const stageOf = (index: number): Stage => (index < current ? 'done' : index === current ? 'current' : 'ahead');
    const hint = cancelledOn
        ? `Prazo cancelado em ${formatPlainDateBR(cancelledOn)}, após a revisão da publicação de origem. Não admite mais andamento.`
        : workflowStepHints[status];
    return (
        <section
            aria-label="Etapas"
            data-surface="solid"
            className="rounded-card border border-border bg-surface px-4 pt-3 pb-4 text-foreground shadow-elev-1"
        >
            <ol className="flex flex-wrap items-center gap-2">
                {WORKFLOW_STATUSES.map((step, index) => (
                    <Step key={step} status={step} order={index + 1} stage={stageOf(index)} trail={trail} />
                ))}
            </ol>
            <p className="mt-2 px-3.5 text-[0.8125rem] text-foreground-muted">
                <Swap value={hint}>{hint}</Swap>
            </p>
        </section>
    );
}
