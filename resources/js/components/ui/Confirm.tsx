import { createContext, type ReactNode, useCallback, useContext, useMemo, useState } from 'react';

import { Button } from './Button';
import { Dialog } from './Dialog';

export type ConfirmOptions = {
    /** The question, naming what will happen: "Excluir a tarefa?". */
    title: string;
    /** What the person should know before answering, e.g. that it cannot be undone. */
    description?: string;
    /** The action's own verb, never "OK". */
    confirmLabel: string;
    cancelLabel?: string;
    /** `danger` for what destroys or cannot be undone: focus then starts on the way out. */
    tone?: 'danger' | 'primary';
};

type Ask = (options: ConfirmOptions) => Promise<boolean>;
type Question = { options: ConfirmOptions; answer: (yes: boolean) => void };

const ConfirmContext = createContext<Ask | null>(null);

/** Pages outside the shell (printables, tests) fall back to the browser's own question. */
const askNatively: Ask = ({ title, description }) =>
    Promise.resolve(window.confirm([title, description].filter(Boolean).join('\n\n')));

/**
 * Asks before something that matters: `if (await confirm({ title, confirmLabel })) …`. The question
 * opens out of the button that was pressed and folds back into it.
 */
export function useConfirm(): Ask {
    return useContext(ConfirmContext) ?? askNatively;
}

function Answers({ options, answer }: Question) {
    const { confirmLabel, cancelLabel = 'Cancelar', tone = 'primary' } = options;
    const danger = tone === 'danger' || undefined;
    return (
        <>
            <Button variant="secondary" data-autofocus={danger} onClick={() => answer(false)}>
                {cancelLabel}
            </Button>
            <Button variant={tone} data-autofocus={!danger || undefined} onClick={() => answer(true)}>
                {confirmLabel}
            </Button>
        </>
    );
}

/** Mount once in the shell, inside the theme. */
export function ConfirmProvider({ children }: { children: ReactNode }) {
    const [question, setQuestion] = useState<Question | null>(null);
    const ask = useCallback<Ask>((options) => {
        return new Promise((resolve) => {
            const answer = (yes: boolean) => {
                setQuestion(null);
                resolve(yes);
            };
            setQuestion({ options, answer });
        });
    }, []);
    const cancel = useMemo(() => () => question?.answer(false), [question]);
    return (
        <ConfirmContext.Provider value={ask}>
            {children}
            <Dialog
                open={question !== null}
                onClose={cancel}
                size="sm"
                title={question?.options.title}
                description={question?.options.description}
                footer={question && <Answers {...question} />}
            />
        </ConfirmContext.Provider>
    );
}
