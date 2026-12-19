import { router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { assistenteText as text } from '../../i18n/assistente';
import { Button, Select, Textarea } from '../ui';
import type { AgentTypeOption, PlanStepItem, RunItem } from './session-types';

const review = text.planReview;

function planSteps(run: RunItem): PlanStepItem[] {
    return run.plan.map((item) => ({ agent_type: item.agent_type, objective: item.objective }));
}

function usePlanEditor(sessionId: number, run: RunItem, agentTypes: AgentTypeOption[]) {
    const [steps, setSteps] = useState<PlanStepItem[]>(() => planSteps(run));
    const [busy, setBusy] = useState(false);

    useEffect(() => {
        setSteps(planSteps(run));
    }, [run.plan_revision, run.plan]);

    const base = `/erp/juridico/agentes/${sessionId}/runs/${run.id}/plan`;
    const options = { preserveScroll: true, onStart: () => setBusy(true), onFinish: () => setBusy(false) };
    const update = (index: number, patch: Partial<PlanStepItem>) =>
        setSteps(steps.map((step, i) => (i === index ? { ...step, ...patch } : step)));
    const moveStep = (index: number, delta: number) => {
        const target = index + delta;
        if (target < 0 || target >= steps.length) return;
        const next = [...steps];
        const [moved] = next.splice(index, 1);
        next.splice(target, 0, moved);
        setSteps(next);
    };
    const removeStep = (index: number) => {
        if (steps.length > 1) setSteps(steps.filter((_, i) => i !== index));
    };
    const addStep = () => {
        if (steps.length >= 4 || agentTypes.length === 0) return;
        setSteps([...steps, { agent_type: agentTypes[0].value, objective: '' }]);
    };
    const subtasks = () => steps.map((s) => ({ agent_type: s.agent_type, objective: s.objective }));
    const savePlan = () =>
        router.put(base, { plan_revision: run.plan_revision, subtasks: subtasks() } as never, options);
    const approvePlan = () => router.post(`${base}/aprovar`, { plan_revision: run.plan_revision }, options);
    const cancelPlan = () => router.post(`${base}/cancelar`, { plan_revision: run.plan_revision }, options);

    return { steps, busy, update, moveStep, removeStep, addStep, savePlan, approvePlan, cancelPlan };
}

type Editor = ReturnType<typeof usePlanEditor>;

function StepControls({ editor, index }: { editor: Editor; index: number }) {
    const { busy, steps } = editor;
    return (
        <div className="flex items-center gap-1">
            <Button
                size="sm"
                variant="secondary"
                disabled={busy || index === 0}
                onClick={() => editor.moveStep(index, -1)}
            >
                {review.moveUp}
            </Button>
            <Button
                size="sm"
                variant="secondary"
                disabled={busy || index === steps.length - 1}
                onClick={() => editor.moveStep(index, 1)}
            >
                {review.moveDown}
            </Button>
            <Button
                size="sm"
                variant="ghost"
                className="text-danger"
                disabled={busy || steps.length <= 1}
                onClick={() => editor.removeStep(index)}
            >
                {review.remove}
            </Button>
        </div>
    );
}

function StepEditor({ editor, index, agentTypes }: { editor: Editor; index: number; agentTypes: AgentTypeOption[] }) {
    const step = editor.steps[index];
    return (
        <div className="space-y-2 rounded-control border border-border bg-surface p-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <label className="flex items-center gap-2 text-xs font-medium text-foreground">
                    <span>{review.agentTypeLabel}</span>
                    <Select
                        value={step.agent_type}
                        onChange={(e) => editor.update(index, { agent_type: e.target.value })}
                        options={agentTypes}
                    />
                </label>
                <StepControls editor={editor} index={index} />
            </div>
            <Textarea
                rows={2}
                value={step.objective}
                aria-label={`${review.objectiveLabel} ${index + 1}`}
                onChange={(e) => editor.update(index, { objective: e.target.value })}
            />
        </div>
    );
}

function PlanActions({ editor }: { editor: Editor }) {
    const { busy } = editor;
    return (
        <div className="flex flex-wrap items-center gap-2 pt-1">
            {editor.steps.length < 4 && (
                <Button size="sm" variant="secondary" disabled={busy} onClick={editor.addStep}>
                    {review.addSubtask}
                </Button>
            )}
            <Button size="sm" variant="secondary" disabled={busy} onClick={editor.savePlan}>
                {review.savePlan}
            </Button>
            <Button size="sm" disabled={busy} onClick={editor.approvePlan}>
                {review.approveAndRun}
            </Button>
            <Button size="sm" variant="danger" disabled={busy} onClick={editor.cancelPlan}>
                {review.cancelPlan}
            </Button>
        </div>
    );
}

export function PlanReviewPanel(props: { sessionId: number; run: RunItem; agentTypes: AgentTypeOption[] }) {
    const { run, agentTypes } = props;
    const editor = usePlanEditor(props.sessionId, run, agentTypes);
    return (
        <section className="space-y-3 rounded-control border border-info/40 bg-info-subtle/40 p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                    <h3 className="text-sm font-semibold text-foreground">{review.title}</h3>
                    <p className="text-xs text-foreground">{review.subtitle}</p>
                </div>
                <span className="text-xs font-medium text-foreground-muted">
                    {review.revisionLabel} #{run.plan_revision}
                </span>
            </div>
            <div className="space-y-3">
                {editor.steps.map((_, index) => (
                    <StepEditor key={index} editor={editor} index={index} agentTypes={agentTypes} />
                ))}
            </div>
            <PlanActions editor={editor} />
        </section>
    );
}
