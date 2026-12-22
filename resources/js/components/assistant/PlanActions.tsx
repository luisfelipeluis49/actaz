import type { MouseEvent } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { Button } from '../ui';
import { useActions } from './context';
import { Parting } from './rooms';
import { usePlan } from './Steps';
import type { AgentRun } from './types';
import type { CardRequest } from './useRequest';

/** The first step without an objective, which is where the person has to write. */
function emptyField(from: HTMLElement): HTMLElement | undefined {
    const fields = from.closest('[data-card]')?.querySelectorAll<HTMLTextAreaElement>('[data-step] textarea') ?? [];
    return Array.from(fields).find((field) => field.value.trim() === '');
}

/** One yes for the whole plan, edited or not, and a way out. */
export function PlanActions({ run, request }: { run: AgentRun; request: CardRequest }) {
    const actions = useActions();
    const plan = usePlan(run);
    const { busy, setError, start } = request;
    const approve = (event: MouseEvent<HTMLElement>) => {
        const missing = emptyField(event.currentTarget);
        if (missing) {
            missing.focus();
            return setError(text.plan.incomplete);
        }
        if (!busy) void start('approve', () => actions.approvePlan(run, plan));
    };
    const cancel = () => {
        if (!busy) void start('cancel', () => actions.cancelPlan(run));
    };
    return (
        <Parting className="flex items-center gap-1">
            <Button size="sm" loading={busy === 'approve'} onClick={approve}>
                {text.plan.approve}
            </Button>
            <Button size="sm" variant="ghost" loading={busy === 'cancel'} onClick={cancel}>
                {text.plan.cancel}
            </Button>
        </Parting>
    );
}
