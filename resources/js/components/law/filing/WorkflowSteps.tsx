import { filingText as t } from '../../../i18n/filingPackages';
import { Card, cn } from '../../ui';
import type { PackageDetail } from './types';
import { type StepKey, type StepState, stepStates, workflowSteps } from './workflow';

const STATE_CLASSES: Record<StepState, string> = {
    done: 'border-success bg-success-subtle text-success-emphasis',
    current: 'border-primary bg-surface text-foreground ring-2 ring-primary',
    pending: 'border-border bg-surface-subtle text-foreground-muted',
};

const STATE_TEXT: Record<StepState, string> = {
    done: t.steps.done,
    current: t.steps.current,
    pending: t.steps.pending,
};

function Step({ step, index, state }: { step: StepKey; index: number; state: StepState }) {
    return (
        <li
            data-step={step}
            data-state={state}
            aria-current={state === 'current' ? 'step' : undefined}
            className={cn(
                'flex min-w-40 flex-1 items-center gap-3 rounded-control border px-3 py-2',
                STATE_CLASSES[state],
            )}
        >
            <span
                aria-hidden="true"
                className="flex size-7 shrink-0 items-center justify-center rounded-full border border-current text-sm font-semibold"
            >
                {state === 'done' ? '✓' : index + 1}
            </span>
            <span className="text-sm">
                <span className="block font-medium">{t.steps[step]}</span>
                <span className="block text-xs">{STATE_TEXT[state]}</span>
            </span>
        </li>
    );
}

/** Step-by-step progress: Rascunho → Pré-checagem → Confirmação humana → [2ª pessoa] → Protocolo & Comprovante. */
export default function WorkflowSteps({ pkg }: { pkg: PackageDetail }) {
    const states = stepStates(pkg);
    return (
        <Card as="section" aria-label={t.steps.label} className="mb-6 p-4">
            <ol className="flex flex-wrap gap-2" data-filing="steps">
                {workflowSteps(pkg).map((step, index) => (
                    <Step key={step} step={step} index={index} state={states[step]} />
                ))}
            </ol>
        </Card>
    );
}
