import { Form, router } from '@inertiajs/react';
import { useState } from 'react';

import { funnelText as text } from '../../../i18n/crm';
import { Lively, Pop, Unfold } from '../../motion';
import { Badge, Button, Dialog, FormField, Input, Notice } from '../../ui';
import { usePendingFocus } from '../focus';
import { CrmIcon, type CrmIconName } from '../icons';
import type { Stage } from './types';

type Direction = 'earlier' | 'later';
type Action = Direction | 'remove';

const stagesPath = '/erp/crm/funil/etapas';
const buttonId = (id: number, action: Action) => `stage-${id}-${action}`;
const formOptions = { preserveScroll: true, preserveState: true };

// After a reorder, keep focus on the moved stage's control (or its other one at an edge). After a
// removal, go to the next row, or to the button for a new stage when no open stage follows.
function successFocus(open: Stage[], id: number, direction?: Direction) {
    if (direction) return [buttonId(id, direction), buttonId(id, direction === 'earlier' ? 'later' : 'earlier')];
    const next = open[open.findIndex((stage) => stage.id === id) + 1];
    return [...(next ? [buttonId(next.id, 'remove'), buttonId(next.id, 'earlier')] : []), 'new-stage'];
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

/** The name is always a field; its button appears once the name is another. */
function NameField({ stage, error, saving }: { stage: Stage; error?: string; saving: boolean }) {
    const [name, setName] = useState(stage.name);
    const label = `${text.stageName} · ${stage.name}`;
    return (
        <>
            <FormField
                id={`stage-name-${stage.id}`}
                label={<span className="sr-only">{label}</span>}
                error={error}
                className="min-w-0 flex-1 !gap-0"
            >
                <Input
                    name="name"
                    value={name}
                    onChange={(event) => setName(event.target.value)}
                    required
                    maxLength={80}
                />
            </FormField>
            {name.trim() !== '' && name !== stage.name && (
                <Pop>
                    <Button
                        type="submit"
                        variant="secondary"
                        loading={saving}
                        aria-label={`${text.rename} · ${stage.name}`}
                    >
                        {text.rename}
                    </Button>
                </Pop>
            )}
        </>
    );
}

function StageName({ stage, change }: { stage: Stage; change: StageChange }) {
    return (
        <Form
            action={`${stagesPath}/${stage.id}`}
            method="patch"
            options={formOptions}
            errorBag={`stage-${stage.id}`}
            className="flex min-w-0 flex-1 items-start gap-2"
            onStart={() => change.setNotice('')}
            onSuccess={() => change.setNotice(text.stageSaved)}
        >
            {({ errors, processing }) => <NameField stage={stage} error={errors.name} saving={processing} />}
        </Form>
    );
}

const ACTIONS: [Action, string, CrmIconName][] = [
    ['earlier', text.earlier, 'up'],
    ['later', text.later, 'down'],
    ['remove', text.removeStage, 'remove'],
];

type OrderProps = { stage: Stage; index: number; openCount: number; change: StageChange };

function StageActions({ stage, index, openCount, change }: OrderProps) {
    const unavailable: Record<Action, boolean> = {
        earlier: index === 0,
        later: index === openCount - 1,
        remove: openCount === 1,
    };
    return (
        <div className="flex h-10 items-center">
            {ACTIONS.map(([action, label, icon]) => (
                <Button
                    key={action}
                    id={buttonId(stage.id, action)}
                    variant="ghost"
                    size="sm"
                    className="w-8 !px-0 text-foreground-muted hover:text-foreground"
                    disabled={unavailable[action]}
                    aria-disabled={change.processing || undefined}
                    aria-label={`${label} · ${stage.name}`}
                    title={label}
                    onClick={() => change.changeStage(stage.id, action === 'remove' ? undefined : action)}
                >
                    <CrmIcon name={icon} />
                </Button>
            ))}
        </div>
    );
}

function StageRow(props: OrderProps) {
    const { stage } = props;
    return (
        <li className="py-2">
            <div className="flex items-start gap-2">
                <StageName key={stage.name} stage={stage} change={props.change} />
                {stage.lawyer_only && (
                    <span className="flex h-10 items-center">
                        <Badge>{text.lawyerOnly}</Badge>
                    </span>
                )}
                {stage.kind === 'open' ? (
                    <StageActions {...props} />
                ) : (
                    <span className="flex h-10 w-24 items-center justify-center">
                        <Badge tone={stage.kind === 'won' ? 'success' : 'neutral'}>{text.outcome[stage.kind]}</Badge>
                    </span>
                )}
            </div>
        </li>
    );
}

function NewStageForm({ change, close }: { change: StageChange; close: () => void }) {
    return (
        <Form
            action={stagesPath}
            method="post"
            options={formOptions}
            errorBag="stage-create"
            onStart={() => change.setNotice('')}
            onSuccess={() => {
                change.setNotice(text.stageSaved);
                close();
            }}
        >
            {({ errors, processing }) => (
                <>
                    <FormField id="new-stage-name" label={text.stageName} error={errors.name} required>
                        <Input name="name" maxLength={80} />
                    </FormField>
                    <div className="mt-4 flex justify-end gap-2">
                        <Button variant="ghost" size="sm" onClick={close}>
                            {text.cancel}
                        </Button>
                        <Button type="submit" size="sm" loading={processing}>
                            {text.addStage}
                        </Button>
                    </div>
                </>
            )}
        </Form>
    );
}

function NewStage({ change }: { change: StageChange }) {
    return (
        <Unfold
            label={text.newStage}
            className="rounded-card border border-border bg-surface-subtle"
            trigger={(props) => (
                <Button {...props} id="new-stage" variant="secondary" size="sm" leadingIcon={<CrmIcon name="plus" />}>
                    {text.addStage}
                </Button>
            )}
        >
            {(close) => <NewStageForm change={change} close={close} />}
        </Unfold>
    );
}

function Stages({ stages }: { stages: Stage[] }) {
    const open = stages.filter((stage) => stage.kind === 'open');
    const change = useStageChange(open);
    return (
        <>
            {change.error && (
                <Notice tone="danger" role="alert" className="mb-3">
                    {change.error}
                </Notice>
            )}
            <Lively className="divide-y divide-border">
                {stages.map((stage, index) => (
                    <StageRow key={stage.id} stage={stage} index={index} openCount={open.length} change={change} />
                ))}
            </Lively>
            {stages.some((stage) => stage.lawyer_only) && (
                <p className="mt-2 text-xs text-foreground-muted">{text.lawyerOnlyHint}</p>
            )}
            <div className="mt-4">
                <NewStage change={change} />
            </div>
            <p role="status" className="sr-only">
                {change.notice}
            </p>
        </>
    );
}

/** The firm's stages: their names, their order and which ones there are. Every change is saved at once. */
export function StagesDialog({ open, onClose, stages }: { open: boolean; onClose: () => void; stages: Stage[] }) {
    return (
        <Dialog open={open} onClose={onClose} title={text.stageSettings} description={text.stageSettingsHint}>
            <Stages stages={stages} />
        </Dialog>
    );
}
