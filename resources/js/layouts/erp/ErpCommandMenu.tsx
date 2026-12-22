import { router } from '@inertiajs/react';
import { useMemo } from 'react';

import { useAssistantCommand } from '../../components/assistant';
import { CommandMenu, useTheme } from '../../components/ui';
import { buildCommandGroups } from './commands';
import type { NavSection } from './nav';

/** The palette opens out of the search bar, also when the shortcut opens it. */
const searchBar = () => document.querySelector<HTMLElement>('[data-shell="search-button"]');

type Props = { sections: NavSection[]; open: boolean; onOpenChange: (open: boolean) => void };

/**
 * Command-shortcut search over the same permission-filtered links as the sidebar, plus quick actions.
 * Its last line hands what was typed to the assistant.
 */
export function ErpCommandMenu({ sections, open, onOpenChange }: Props) {
    const { resolvedTheme, setPreference } = useTheme();
    const groups = useMemo(
        () =>
            buildCommandGroups(sections, {
                navigate: (href) => router.visit(href),
                setTheme: setPreference,
                resolvedTheme,
            }),
        [sections, setPreference, resolvedTheme],
    );
    return (
        <CommandMenu
            groups={groups}
            always={useAssistantCommand()}
            open={open}
            onOpenChange={onOpenChange}
            origin={searchBar}
            label="Buscar no ActaZ"
            placeholder="Buscar páginas e ações…"
        />
    );
}
