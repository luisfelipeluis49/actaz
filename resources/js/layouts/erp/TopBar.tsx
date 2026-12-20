import { router } from '@inertiajs/react';

import { GlassButton } from '../../components/liquid-glass';
import {
    GlassDropdownMenu,
    GlassDropdownMenuContent,
    GlassDropdownMenuItem,
    GlassDropdownMenuTrigger,
} from '../../components/liquid-glass/glass-dropdown-menu';
import { useCommandShortcut } from '../../components/ui';
import type { InAppNotification } from '../../i18n/notifications';
import { ShellIcon } from './icons';
import type { NavSection } from './nav';
import { NotificationBell } from './NotificationBell';
import { useShellProps } from './useShell';

type TopBarProps = {
    drawerId: string;
    drawerOpen: boolean;
    onOpenDrawer: () => void;
    onOpenSearch: () => void;
    notifications: InAppNotification[];
    unreadCount: number;
};

/** Area names by URL prefix (longest prefix first); pages outside them show no label. */
const AREAS: Array<[string, string]> = [
    ['/erp/juridico', 'Jurídico'],
    ['/erp/crm', 'CRM'],
    ['/erp/financeiro', 'Financeiro'],
    ['/erp/administracao', 'Administração'],
    ['/erp/notificacoes', 'Notificações'],
    ['/erp', 'Início'],
];

export function areaLabel(url: string): string | null {
    const path = url.split('?')[0];
    const match = AREAS.find(([prefix]) => path === prefix || path.startsWith(`${prefix}/`));
    return match ? match[1] : null;
}

/** Quick-create destinations; only those the user's sidebar already offers are shown. */
const QUICK_LINKS = [
    { label: 'Processos', href: '/erp/juridico/processos' },
    { label: 'Contatos', href: '/erp/crm/contacts' },
    { label: 'Agenda', href: '/erp/crm/agenda' },
];

export function availableQuickLinks(sections: NavSection[]) {
    const allowed = new Set(sections.flatMap((section) => section.items.map((item) => item.href)));
    return QUICK_LINKS.filter((link) => allowed.has(link.href));
}

function MenuButton({
    drawerId,
    drawerOpen,
    onOpenDrawer,
}: Pick<TopBarProps, 'drawerId' | 'drawerOpen' | 'onOpenDrawer'>) {
    return (
        <GlassButton
            onClick={onOpenDrawer}
            aria-expanded={drawerOpen}
            aria-controls={drawerId}
            aria-haspopup="dialog"
            data-shell="menu-button"
            icon={<ShellIcon name="menu" className="size-4" />}
            iconPosition="start"
            className="lg:hidden"
        >
            <span className="max-sm:sr-only">Menu</span>
        </GlassButton>
    );
}

/** Opens the command menu; the same menu also opens with the OS command shortcut anywhere. */
function SearchButton({ onOpenSearch }: { onOpenSearch: () => void }) {
    const shortcut = useCommandShortcut();
    return (
        <GlassButton
            onClick={onOpenSearch}
            aria-keyshortcuts={shortcut.aria}
            aria-haspopup="dialog"
            aria-label="Buscar ou executar um comando"
            data-shell="search-button"
            icon={<ShellIcon name="search" className="size-4" />}
            iconPosition="start"
            className="w-full justify-start font-normal text-foreground-muted max-sm:w-10 max-sm:!px-0"
        >
            <span className="max-sm:sr-only sm:flex-1 sm:text-left">Buscar ou executar um comando…</span>
            <span aria-hidden="true" className="ml-auto hidden gap-1 sm:flex" data-shell="search-shortcut">
                {shortcut.label.map((key) => (
                    <kbd
                        key={key}
                        className="rounded-md border border-border bg-surface/60 px-1.5 font-sans text-xs text-foreground-muted"
                    >
                        {key}
                    </kbd>
                ))}
            </span>
        </GlassButton>
    );
}

function NewMenu({ links }: { links: ReturnType<typeof availableQuickLinks> }) {
    if (links.length === 0) return null;
    return (
        <GlassDropdownMenu>
            <GlassDropdownMenuTrigger asChild>
                <GlassButton material="tinted" className="bg-primary text-primary-foreground" data-shell="new-menu">
                    Novo
                </GlassButton>
            </GlassDropdownMenuTrigger>
            <GlassDropdownMenuContent align="end" aria-label="Criar ou abrir">
                {links.map((link) => (
                    <GlassDropdownMenuItem key={link.href} onSelect={() => router.visit(link.href)}>
                        {link.label}
                    </GlassDropdownMenuItem>
                ))}
            </GlassDropdownMenuContent>
        </GlassDropdownMenu>
    );
}

/**
 * Plain, transparent top bar over the app's light field (one 40 px row): Menu (below `lg`) and
 * the area label on the left, the search trigger as the bar's main control in the middle, the
 * notification bell and the primary "Novo" menu on the right.
 */
export function TopBar({ notifications, unreadCount, ...actions }: TopBarProps) {
    const { url, sections } = useShellProps();
    const area = areaLabel(url);
    return (
        <header
            data-shell="topbar"
            className="sticky top-0 z-30 flex h-16 min-w-0 items-center gap-2 border-b border-border/70 px-3 sm:gap-3 sm:px-6 print:hidden"
        >
            <MenuButton {...actions} />
            {area && <p className="hidden shrink-0 text-sm font-medium text-foreground-muted lg:block">{area}</p>}
            <div className="mx-auto min-w-0 flex-1 max-sm:flex-none sm:max-w-[560px]">
                <SearchButton onOpenSearch={actions.onOpenSearch} />
            </div>
            <NotificationBell notifications={notifications} unreadCount={unreadCount} />
            <NewMenu links={availableQuickLinks(sections)} />
        </header>
    );
}
