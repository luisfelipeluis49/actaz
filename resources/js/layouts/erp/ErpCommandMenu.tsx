import { router } from '@inertiajs/react';
import { useMemo, useState } from 'react';

import { useAssistantCommand } from '../../components/assistant';
import { CommandMenu, useTheme } from '../../components/ui';
import { searchText } from '../../i18n/search';
import { buildCommandGroups } from './commands';
import type { NavSection } from './nav';
import { useServerSearch } from './useServerSearch';

/** The palette opens out of the search bar, also when the shortcut opens it. */
const searchBar = () => document.querySelector<HTMLElement>('[data-shell="search-button"]');

type Props = { sections: NavSection[]; open: boolean; onOpenChange: (open: boolean) => void };

const visit = (href: string) => router.visit(href);

/**
 * Command-shortcut search over the same permission-filtered links as the sidebar, quick actions and the records the
 * server finds. Its last line hands what was typed to the assistant.
 */
export function ErpCommandMenu({ sections, open, onOpenChange }: Props) {
    const { resolvedTheme, setPreference } = useTheme();
    const groups = useMemo(
        () =>
            buildCommandGroups(sections, {
                navigate: visit,
                setTheme: setPreference,
                resolvedTheme,
            }),
        [sections, setPreference, resolvedTheme],
    );
    const [query, setQuery] = useState('');
    const remote = useServerSearch(open ? query : '', visit);
    return (
        <CommandMenu
            groups={groups}
            always={useAssistantCommand()}
            remote={remote}
            onQueryChange={setQuery}
            open={open}
            onOpenChange={onOpenChange}
            origin={searchBar}
            label="Buscar no ActaZ"
            placeholder={searchText.placeholder}
        />
    );
}
