import { router } from '@inertiajs/react';
import { useCallback } from 'react';

import { useActions, useOnOwnPage } from './context';
import type { Origin } from './flights';
import { mainComposer } from './places';
import { ASSISTANT_HREF } from './screen';
import { usePanelOpen } from './usePanelOpen';

/**
 * Leads to the assistant from anywhere in the shell, with the cursor in the composer: the one of the
 * panel, or of the Assistente page itself. The panel grows out of `origin`, and `words` are put in
 * the composer for the person to finish.
 */
export function useOpenAssistant(): (origin?: Origin, words?: string) => void {
    const { openPanel, write } = useActions();
    const onOwnPage = useOnOwnPage();
    return useCallback(
        (origin, words) => {
            if (words) write({ text: words, error: null });
            openPanel({ origin });
            if (onOwnPage && !mainComposer()) router.visit(ASSISTANT_HREF);
        },
        [onOwnPage, openPanel, write],
    );
}

/** What the pill and its shortcut do. */
export function useToggle(): () => void {
    const { closePanel } = useActions();
    const show = useOpenAssistant();
    const open = usePanelOpen();
    return useCallback(() => (open ? closePanel() : show()), [open, show, closePanel]);
}
