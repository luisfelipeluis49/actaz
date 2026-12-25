import { usePage } from '@inertiajs/react';
import { useCallback, useEffect, useMemo, useState } from 'react';

import type { InAppNotification } from '../../i18n/notifications';
import { type NavAuth, type SiteIdentityChecklist, visibleNavSections } from './nav';
import type { ShellUser } from './Sidebar';

const DESKTOP_QUERY = '(min-width: 64rem)';

export type ErpPageProps = {
    supervisor_name?: string;
    auth?: NavAuth & { user?: { name: string; email: string } };
    siteIdentity?: SiteIdentityChecklist | null;
    /** Latest unread in-app notifications (at most 10) and the total unread count (#101). */
    notifications?: InAppNotification[];
    unread_notifications_count?: number;
};

/** Shared page props the shell needs, with the navigation already filtered by permission. */
export function useShellProps() {
    const page = usePage<ErpPageProps>();
    const { auth, siteIdentity, supervisor_name: supervisorName } = page.props;
    const sections = useMemo(() => visibleNavSections(auth, siteIdentity), [auth, siteIdentity]);
    const user: ShellUser = auth?.user;
    const notifications = Array.isArray(page.props.notifications) ? page.props.notifications : [];
    const unreadCount = Math.max(0, Number(page.props.unread_notifications_count ?? 0) || 0);
    return { url: page.url, auth, sections, siteIdentity, supervisorName, user, notifications, unreadCount };
}

/** The drawer is hidden from `lg` up; close it there so the page never stays inert behind it. */
function useCloseAtDesktop(open: boolean, setOpen: (open: boolean) => void) {
    useEffect(() => {
        if (!open || typeof window.matchMedia !== 'function') return undefined;
        const query = window.matchMedia(DESKTOP_QUERY);
        const onChange = () => {
            if (query.matches) setOpen(false);
        };
        onChange();
        query.addEventListener('change', onChange);
        return () => query.removeEventListener('change', onChange);
    }, [open, setOpen]);
}

/** Drawer state that resets whenever the Inertia URL changes (route change closes the drawer). */
export function useDrawer(url: string) {
    const [state, setState] = useState({ open: false, url });
    const open = state.open && state.url === url;
    const setOpen = useCallback((next: boolean) => setState({ open: next, url }), [url]);
    useCloseAtDesktop(open, setOpen);
    return [open, setOpen] as const;
}
