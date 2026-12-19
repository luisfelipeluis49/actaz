import { usePage } from '@inertiajs/react';
import { useCallback, useMemo, useState } from 'react';

import { type NavAuth, type SiteIdentityChecklist, visibleNavSections } from './nav';
import type { ShellUser } from './Sidebar';

export type ErpPageProps = {
    supervisor_name?: string;
    auth?: NavAuth & { user?: { name: string; email: string } };
    siteIdentity?: SiteIdentityChecklist | null;
};

/** Shared page props the shell needs, with the navigation already filtered by permission. */
export function useShellProps() {
    const page = usePage<ErpPageProps>();
    const { auth, siteIdentity, supervisor_name: supervisorName } = page.props;
    const sections = useMemo(() => visibleNavSections(auth, siteIdentity), [auth, siteIdentity]);
    const user: ShellUser = auth?.user;
    return { url: page.url, sections, siteIdentity, supervisorName, user };
}

/** Drawer state that resets whenever the Inertia URL changes (route change closes the drawer). */
export function useDrawer(url: string) {
    const [state, setState] = useState({ open: false, url });
    const open = state.open && state.url === url;
    const setOpen = useCallback((next: boolean) => setState({ open: next, url }), [url]);
    return [open, setOpen] as const;
}
