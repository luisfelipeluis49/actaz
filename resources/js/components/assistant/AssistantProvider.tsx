import { type ReactNode, useEffect, useMemo, useRef } from 'react';

import { flattenNavItems, type NavSection } from '../../layouts/erp/nav';
import { Announcer } from './Announcer';
import { AssistantContext, useOnOwnPage, useScreen } from './context';
import { useFollowing, useFreshData } from './lifecycle';
import { createLink } from './link';
import { ASSISTANT_HREF } from './screen';
import type { AskContext } from './types';
import { usePanelOpen } from './usePanelOpen';

/** The assistant belongs to whoever has its link in the sidebar: one rule for all of the shell. */
export function hasAssistant(sections: NavSection[]): boolean {
    return sections.some((section) => flattenNavItems(section.items).some((link) => link.href === ASSISTANT_HREF));
}

type Here = { watched: boolean; onOwnPage: boolean; context: AskContext | null };

/** Tells the store where the person is, and asks the server for news at the right moments. */
function Attendant({ here }: { here: { current: Here } }) {
    const onOwnPage = useOnOwnPage();
    const shown = usePanelOpen();
    const { context } = useScreen();
    useEffect(() => {
        here.current = { watched: shown || onOwnPage, onOwnPage, context };
    }, [here, shown, onOwnPage, context]);
    useFreshData(shown || onOwnPage);
    useFollowing();
    return <Announcer />;
}

/** One assistant for the whole shell (#394). It stays while pages change behind it. */
export function AssistantProvider({ sections, children }: { sections: NavSection[]; children: ReactNode }) {
    const available = hasAssistant(sections);
    const here = useRef<Here>({ watched: false, onOwnPage: false, context: null });
    const link = useMemo(
        () =>
            createLink(
                {
                    watched: () => here.current.watched,
                    onOwnPage: () => here.current.onOwnPage,
                    context: () => here.current.context,
                },
                available,
            ),
        [available],
    );
    return (
        <AssistantContext.Provider value={link}>
            {children}
            {available && <Attendant here={here} />}
        </AssistantContext.Provider>
    );
}
