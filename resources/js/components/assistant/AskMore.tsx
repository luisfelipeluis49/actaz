import { useEffect, useRef, useState } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { Composer } from './Composer';
import { useActions } from './context';
import { IconButton } from './IconButton';
import { type ComposerDraft, EMPTY_DRAFT } from './state';
import type { AgentRun } from './types';

/** Asks again about the same case or contact. Each question is a task of its own, with its own card. */
export function AskMore({ run, onDone }: { run: AgentRun; onDone: () => void }) {
    const actions = useActions();
    const field = useRef<HTMLTextAreaElement>(null);
    const [draft, setDraft] = useState<ComposerDraft>(EMPTY_DRAFT);
    useEffect(() => field.current?.focus({ preventScroll: true }), []);
    const onSend = async (prompt: string, origin: HTMLElement) => {
        const outcome = await actions.followUp(run.session_id, prompt, { routingMode: draft.mode, origin });
        if (outcome.ok) onDone();
        return outcome;
    };
    return (
        <div
            data-assistant="ask-more"
            onKeyDown={(event) => {
                if (event.key !== 'Escape') return;
                event.stopPropagation();
                onDone();
            }}
            className="flex items-end gap-1"
        >
            <div className="min-w-0 flex-1">
                <Composer
                    size="line"
                    field={field}
                    draft={draft}
                    onChange={(change) => setDraft((before) => ({ ...before, ...change }))}
                    onSend={onSend}
                    label={text.card.askMorePlaceholder}
                    placeholder={text.card.askMorePlaceholder}
                />
            </div>
            <IconButton icon="close" label={text.card.back} onClick={onDone} className="mb-0.5" />
        </div>
    );
}
