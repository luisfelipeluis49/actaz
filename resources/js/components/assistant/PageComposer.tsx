import { type RefObject, useRef, useState } from 'react';

import { type LegalWorkflowCatalogItem, LegalWorkflowPicker } from '../assistente/LegalWorkflowPicker';
import { useCalled } from './AskComposer';
import { CaseChoice, WORKFLOW_FLIGHT, WorkflowChip } from './Choices';
import { Composer } from './Composer';
import { useActions, useAssistantState, useLink } from './context';
import type { Outcome } from './desk';
import { fillIn } from './fillIn';
import type { ComposerDraft } from './state';
import type { LinkedCase } from './types';

type Workflow = LegalWorkflowCatalogItem;

/** The chosen workflow. Its suggested words fill the field and leave with it, unless the person wrote their own. */
function useWorkflow(workflows: Workflow[], draft: ComposerDraft, field: RefObject<HTMLTextAreaElement | null>) {
    const actions = useActions();
    const { flights } = useLink();
    const [workflow, setWorkflow] = useState<Workflow | null>(null);
    const [refusal, setRefusal] = useState<string | undefined>();
    const written = draft.text.trim();
    const suggested = workflows.some((item) => item.default_prompt_hint.trim() === written);
    const choose = (next: Workflow | null) => {
        setWorkflow(next);
        setRefusal(undefined);
    };
    const pick = (next: Workflow | null, card?: HTMLElement) => {
        if (next && !workflow) flights.leave(WORKFLOW_FLIGHT, card);
        choose(next);
        if (written === '' || suggested) {
            actions.write({ text: next?.default_prompt_hint ?? '', error: null });
            fillIn(field.current);
        }
        /* The arrow keys go on through the cards; a click leads to the text that has just come in. */
        if (!card?.querySelector(':focus-visible')) field.current?.focus({ preventScroll: true });
    };
    return { workflow, refusal, setRefusal, choose, pick };
}

type PageComposerProps = { cases: LinkedCase[]; workflows: Workflow[]; workflowsEnabled: boolean };

/** The request as it is put together here: the words, a case and a workflow. */
function useRequestParts(workflows: Workflow[]) {
    const actions = useActions();
    const draft = useAssistantState((state) => state.draft);
    const field = useRef<HTMLTextAreaElement>(null);
    const caseField = useRef<HTMLSelectElement>(null);
    const [about, setAbout] = useState<LinkedCase | null>(null);
    const { workflow, refusal, setRefusal, choose, pick } = useWorkflow(workflows, draft, field);
    const sealed = Boolean(about?.is_sealed);
    /** What the server refuses is said where it was chosen: at the case, at the workflows, or under the text. */
    const settle = (outcome: Outcome): Outcome => {
        if (outcome.ok) choose(null);
        else if (outcome.field === 'legal_case_id') caseField.current?.focus({ preventScroll: true });
        if (outcome.ok || outcome.field !== 'workflow_key') return outcome;
        setRefusal(outcome.message);
        return { ...outcome, message: '' };
    };
    const send = async (prompt: string, origin: HTMLElement) =>
        settle(
            await actions.send(prompt, {
                context: about && { case: about },
                workflowKey: workflow?.key,
                routingMode: draft.mode,
                files: sealed ? [] : draft.files,
                origin,
            }),
        );
    return { draft, field, caseField, about, setAbout, sealed, workflow, refusal, pick, send };
}

/** The composer of the Assistente page (#394): any case the person can see, and the legal workflows. */
export function PageComposer({ cases, workflows, workflowsEnabled }: PageComposerProps) {
    const { write } = useActions();
    const parts = useRequestParts(workflows);
    const { draft, field, sealed, workflow, pick } = parts;
    useCalled(field);
    return (
        <div className="space-y-6">
            <Composer
                {...{ main: true, size: 'page', field, draft, sealed }}
                onChange={write}
                onSend={parts.send}
                context={
                    <div className="flex min-w-0 flex-wrap gap-1.5 px-4 pt-3.5">
                        <CaseChoice
                            cases={cases}
                            chosen={parts.about}
                            onChoose={parts.setAbout}
                            field={parts.caseField}
                        />
                        {workflow && <WorkflowChip workflow={workflow} onRemove={() => pick(null)} />}
                    </div>
                }
            />
            {workflows.length > 0 && (
                <LegalWorkflowPicker
                    workflows={workflows}
                    enabled={workflowsEnabled}
                    selectedKey={workflow?.key ?? ''}
                    onSelect={pick}
                    error={parts.refusal}
                />
            )}
        </div>
    );
}
