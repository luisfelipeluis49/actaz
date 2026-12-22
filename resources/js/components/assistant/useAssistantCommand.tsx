import { router } from '@inertiajs/react';
import { useCallback, useMemo } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { NavIcon } from '../../layouts/erp/NavIcons';
import { type CommandGroup, useCommandShortcut } from '../ui';
import { PROMPT_MIN } from './Composer';
import { useActions, useAssistantState, useLink, useScreen } from './context';
import { ASSISTANT_HREF, isOwnPage } from './screen';
import { useOpenAssistant } from './useToggle';

type Offer = (query: string) => CommandGroup;
type Item = CommandGroup['items'][number];

const offer = (item: Pick<Item, 'label' | 'hint' | 'onSelect'>): CommandGroup => ({
    id: 'assistente',
    label: text.command.group,
    items: [{ id: 'assistente', icon: <NavIcon name="sparkles" className="size-4 shrink-0" />, ...item }],
});

/** Hands the words over. A conversation and its audit do not show other tasks: their list does. */
function useHandOver() {
    const { ask } = useActions();
    const { key: path } = useScreen();
    return useCallback(
        (words: string, origin?: HTMLElement) => {
            const elsewhere = isOwnPage(path) && path !== ASSISTANT_HREF;
            void ask(words, { origin: elsewhere ? null : origin });
            if (elsewhere) router.visit(ASSISTANT_HREF);
        },
        [ask, path],
    );
}

/**
 * The last line of the command menu: it hands over what was typed in the search, or just opens the
 * assistant. Nothing for users without it.
 */
export function useAssistantCommand(): Offer | undefined {
    const { available } = useLink();
    const enabled = useAssistantState((state) => state.aiEnabled === true);
    const [modifier] = useCommandShortcut().label;
    const open = useOpenAssistant();
    const handOver = useHandOver();
    return useMemo(() => {
        if (!available) return undefined;
        return (query) => {
            const words = query.trim();
            if (enabled && words.length >= PROMPT_MIN) {
                return offer({ label: text.command.ask(words), onSelect: (line) => handOver(words, line) });
            }
            return offer({ label: text.command.open, hint: `${modifier} J`, onSelect: (line) => open(line, words) });
        };
    }, [available, enabled, modifier, open, handOver]);
}
