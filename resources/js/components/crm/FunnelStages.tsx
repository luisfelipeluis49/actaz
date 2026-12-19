import { Form, router } from '@inertiajs/react';
import { useState } from 'react';
import { funnelText as text } from '../../i18n/crm';
import { CrmField, crmButton, crmField } from './Fields';
import { busyProps, usePendingFocus } from './focus';

export interface Stage {
    id: number;
    name: string;
    kind: 'open' | 'won' | 'lost';
    lawyer_only: boolean;
}

type Direction = 'earlier' | 'later';

const stagesPath = '/erp/crm/funil/etapas';
const actionClass =
    'ax-focus-ring rounded-control px-2 py-1 text-sm text-foreground underline underline-offset-2 hover:bg-surface-subtle disabled:opacity-55 aria-disabled:opacity-55';
const buttonId = (id: number, action: Direction | 'remove') => `stage-${id}-${action}`;
const formOptions = { preserveScroll: true, preserveState: true };

// After a reorder, keep focus on the moved stage's control (or its other one at an edge). After a
// removal, go to the next row, or to the new-stage field when no open stage follows.
function successFocus(open: Stage[], id: number, direction?: Direction) {
    if (direction) return [buttonId(id, direction), buttonId(id, direction === 'earlier' ? 'later' : 'earlier')];
    const next = open[open.findIndex((stage) => stage.id === id) + 1];
    return [...(next ? [buttonId(next.id, 'remove'), buttonId(next.id, 'earlier')] : []), 'new-stage-name'];
}

function useStageChange(open: Stage[]) {
    const [notice, setNotice] = useState('');
    const [error, setError] = useState('');
    const [processing, setProcessing] = useState(false);
    const focusAfterRender = usePendingFocus();

    function changeStage(id: number, direction?: Direction) {
        if (processing) return;
        setNotice('');
        setError('');
        setProcessing(true);
        const options = {
            ...formOptions,
            onSuccess: () => {
                setNotice(text.stageSaved);
                focusAfterRender(successFocus(open, id, direction));
            },
            onError: (errors: Record<string, string>) => {
                setError(Object.values(errors).join(' '));
                focusAfterRender([buttonId(id, direction ?? 'remove')]);
            },
            onFinish: () => setProcessing(false),
        };
        if (direction) router.patch(`${stagesPath}/${id}/posicao`, { direction }, options);
        else router.delete(`${stagesPath}/${id}`, options);
    }

    return { notice, setNotice, error, processing, changeStage };
}

type StageChange = ReturnType<typeof useStageChange>;

function describedBy(stage: Stage, error?: string) {
    const ids = [stage.lawyer_only && `stage-name-${stage.id}-access`, error && `stage-name-${stage.id}-error`];
    return ids.filter(Boolean).join(' ') || undefined;
}

function StageNameField({ stage, error }: { stage: Stage; error?: string }) {
    return (
        <CrmField id={`stage-name-${stage.id}`} label={`${text.stageName} · ${stage.name}`} error={error}>
            {stage.lawyer_only && (
                <p id={`stage-name-${stage.id}-access`} className="text-sm text-foreground-muted">
                    {text.lawyerOnly}
                </p>
            )}
            <input
                id={`stage-name-${stage.id}`}
                name="name"
                className={crmField}
                defaultValue={stage.name}
                required
                maxLength={80}
                aria-invalid={Boolean(error)}
                aria-describedby={describedBy(stage, error)}
            />
        </CrmField>
    );
}

function RenameForm({ stage, change }: { stage: Stage; change: StageChange }) {
    return (
        <Form
            action={`${stagesPath}/${stage.id}`}
            method="patch"
            options={formOptions}
            errorBag={`stage-${stage.id}`}
            className="flex flex-wrap items-end gap-2"
            onStart={() => change.setNotice('')}
            onSuccess={() => change.setNotice(text.stageSaved)}
        >
            {({ errors, processing: saving }) => (
                <>
                    <StageNameField stage={stage} error={errors.name} />
                    <button
                        type="submit"
                        className={crmButton}
                        aria-label={`${text.rename} · ${stage.name}`}
                        {...busyProps(saving)}
                    >
                        {text.rename}
                    </button>
                </>
            )}
        </Form>
    );
}

type OrderProps = { stage: Stage; index: number; openCount: number; change: StageChange };

function OrderButtons({ stage, index, openCount, change }: OrderProps) {
    const actions = [
        ['earlier', text.earlier, index === 0],
        ['later', text.later, index === openCount - 1],
        ['remove', text.removeStage, openCount === 1],
    ] as const;
    return (
        <div className="flex flex-wrap gap-1">
            {actions.map(([action, label, disabled]) => (
                <button
                    key={action}
                    type="button"
                    id={buttonId(stage.id, action)}
                    className={actionClass}
                    disabled={disabled}
                    aria-disabled={change.processing || undefined}
                    aria-label={`${label} · ${stage.name}`}
                    onClick={() => change.changeStage(stage.id, action === 'remove' ? undefined : action)}
                >
                    {label}
                </button>
            ))}
        </div>
    );
}

function NewStageForm({ change }: { change: StageChange }) {
    return (
        <Form
            action={stagesPath}
            method="post"
            options={formOptions}
            resetOnSuccess
            errorBag="stage-create"
            className="mt-3 flex flex-wrap items-end gap-2"
            onStart={() => change.setNotice('')}
            onSuccess={() => change.setNotice(text.stageSaved)}
        >
            {({ errors, processing: saving }) => (
                <>
                    <CrmField id="new-stage-name" label={text.newStage} error={errors.name}>
                        <input
                            id="new-stage-name"
                            name="name"
                            className={crmField}
                            required
                            maxLength={80}
                            aria-invalid={Boolean(errors.name)}
                            aria-describedby={errors.name ? 'new-stage-name-error' : undefined}
                        />
                    </CrmField>
                    <button type="submit" className={crmButton} {...busyProps(saving)}>
                        {text.addStage}
                    </button>
                </>
            )}
        </Form>
    );
}

export default function FunnelStages({ stages }: { stages: Stage[] }) {
    const open = stages.filter((stage) => stage.kind === 'open');
    const change = useStageChange(open);

    return (
        <details className="max-w-2xl rounded-card border border-border bg-surface px-4 py-3 text-foreground shadow-elev-1">
            <summary className="ax-focus-ring cursor-pointer rounded-sm text-sm font-medium">
                {text.stageSettings}
            </summary>
            <ul className="mt-3 divide-y divide-border">
                {stages.map((stage, index) => (
                    <li key={stage.id} className="space-y-2 py-3">
                        <RenameForm stage={stage} change={change} />
                        {stage.kind === 'open' && (
                            <OrderButtons stage={stage} index={index} openCount={open.length} change={change} />
                        )}
                    </li>
                ))}
            </ul>
            <NewStageForm change={change} />
            <p role="status" className="mt-2 text-sm text-foreground-muted">
                {change.notice}
            </p>
            {change.error && (
                <p role="alert" className="mt-2 text-sm font-medium text-danger">
                    {change.error}
                </p>
            )}
        </details>
    );
}
