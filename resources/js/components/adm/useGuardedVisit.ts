import { type ConfirmOptions, useConfirm } from '../ui';
import { useSubmitOnce } from '../law/useSubmitOnce';

/** Spread into the Inertia visit, so the guard opens again when the server has answered. */
export type VisitDone = { onFinish: () => void };

/**
 * One server action at a time: a second press while the first is on its way does nothing. With a
 * `question`, it is asked first and only a yes sends.
 */
export function useGuardedVisit() {
    const confirm = useConfirm();
    const { submitting, start, finish } = useSubmitOnce();
    const ask = async (send: (done: VisitDone) => void, question?: ConfirmOptions) => {
        /* A second press does not even ask. The buttons stay focusable while the first is on its way. */
        if (submitting) return;
        if (question && !(await confirm(question))) return;
        if (!start()) return;
        send({ onFinish: finish });
    };
    const run = (send: (done: VisitDone) => void, question?: ConfirmOptions) => void ask(send, question);
    return { submitting, run };
}
