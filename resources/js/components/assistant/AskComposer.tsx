import { type RefObject, useEffect, useRef } from 'react';

import { Composer, type ComposerSize } from './Composer';
import { ContextChip } from './ComposerField';
import { useActions, useAssistantState, useLink, useScreen } from './context';
import { fillIn } from './fillIn';
import type { Screen } from './screen';
import { Suggestions } from './Suggestions';
import type { AskContext } from './types';

/** Puts the cursor here when someone asks for the composer, wherever they ask from. */
export function useCalled(field: RefObject<HTMLTextAreaElement | null>): void {
    const { answered } = useLink();
    const calls = useAssistantState((state) => state.calls);
    useEffect(() => {
        if (answered.current === calls) return;
        answered.current = calls;
        const { current: input } = field;
        input?.focus({ preventScroll: true });
        input?.setSelectionRange(input.value.length, input.value.length);
    }, [answered, calls, field]);
}

function chipOf(context: AskContext | null, screen: Screen, onRemove: (screen: string) => void) {
    const about = context?.case ?? context?.contact;
    if (!about) return null;
    return (
        <ContextChip
            kind={context?.case ? 'case' : 'contact'}
            label={about.label}
            sealed={Boolean(context?.case?.is_sealed)}
            onRemove={() => onRemove(screen.key)}
        />
    );
}

/** The composer of the panel: it knows the screen behind and what is worth asking about it. */
export function AskComposer({ size = 'panel' }: { size?: ComposerSize }) {
    const actions = useActions();
    const draft = useAssistantState((state) => state.draft);
    const hasTasks = useAssistantState((state) => state.runs.length > 0);
    const { context, ...screen } = useScreen();
    const field = useRef<HTMLTextAreaElement>(null);
    useCalled(field);
    const sealed = Boolean(context?.case?.is_sealed);
    const fill = (words: string) => {
        actions.write({ text: words, error: null });
        fillIn(field.current);
        field.current?.focus({ preventScroll: true });
    };
    return (
        <>
            {draft.text === '' && (
                <Suggestions items={screen.suggestions} oneRow={size === 'panel' && hasTasks} onPick={fill} />
            )}
            <Composer
                main
                size={size}
                field={field}
                draft={draft}
                onChange={actions.write}
                sealed={sealed}
                context={chipOf(context, screen, actions.dropContext)}
                onSend={(prompt, origin) => {
                    const files = sealed ? [] : draft.files;
                    return actions.send(prompt, { context, routingMode: draft.mode, files, origin });
                }}
            />
        </>
    );
}
