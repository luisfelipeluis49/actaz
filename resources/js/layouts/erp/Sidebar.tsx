import { Link, router } from '@inertiajs/react';

import { GlassSurface } from '../../components/ui';
import { ptBR } from '../../i18n/pt-BR';
import type { NavSection } from './nav';
import { NavList } from './NavList';

export type ShellUser = { name: string; email: string } | undefined;

export function Brand({ firmName }: { firmName: string }) {
    return (
        <div className="min-w-0">
            <Link
                href="/erp"
                className="ax-focus-ring rounded-control font-serif text-2xl leading-tight text-foreground"
            >
                {ptBR.appName}
            </Link>
            <p className="mt-0.5 truncate text-xs text-foreground-muted">{firmName}</p>
        </div>
    );
}

/** Signed-in user and the logout action (POST /logout). */
export function UserFooter({ user }: { user: ShellUser }) {
    return (
        <div className="flex items-center justify-between gap-2 border-t border-border px-5 py-4 print:hidden">
            <div className="min-w-0">
                <p className="truncate text-sm font-medium text-foreground">{user?.name ?? 'Usuário'}</p>
                <p className="truncate text-xs text-foreground-muted">{user?.email ?? ''}</p>
            </div>
            <button
                type="button"
                onClick={() => router.post('/logout')}
                className="ax-focus-ring shrink-0 rounded-control border border-border-strong px-2.5 py-1.5 text-xs font-medium text-foreground hover:bg-surface-subtle"
            >
                {ptBR.auth.logout}
            </button>
        </div>
    );
}

type SidebarProps = { firmName: string; sections: NavSection[]; currentUrl: string; user: ShellUser };

/** Persistent glass sidebar from `lg` up; below that the drawer takes over. */
export function DesktopSidebar({ firmName, sections, currentUrl, user }: SidebarProps) {
    return (
        <GlassSurface
            as="aside"
            level="frosted"
            radius={0}
            aria-label="Barra lateral"
            data-shell="sidebar"
            className="sticky top-0 hidden h-dvh w-72 shrink-0 flex-col rounded-none border-y-0 border-l-0 lg:flex print:hidden"
        >
            <div className="border-b border-border px-5 py-4">
                <Brand firmName={firmName} />
            </div>
            <NavList sections={sections} currentUrl={currentUrl} className="min-h-0 flex-1 overflow-y-auto" />
            <UserFooter user={user} />
        </GlassSurface>
    );
}
