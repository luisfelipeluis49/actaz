import { router } from '@inertiajs/react';

import { AssistantPill, hasAssistant } from '../../components/assistant';
import { GlassButton } from '../../components/liquid-glass';
import {
    GlassDropdownMenu,
    GlassDropdownMenuContent,
    GlassDropdownMenuItem,
    GlassDropdownMenuTrigger,
} from '../../components/liquid-glass/glass-dropdown-menu';
import { cn, useCommandShortcut } from '../../components/ui';
import type { InAppNotification } from '../../i18n/notifications';
import { Breadcrumb } from './Breadcrumb';
import { ShellIcon } from './icons';
import type { NavSection } from './nav';
import { currentPathOf } from './NavList';
import { NotificationBell } from './NotificationBell';
import { crumbsOf, placeOf } from './place';
import { useShellProps } from './useShell';

type TopBarProps = {
    drawerId: string;
    drawerOpen: boolean;
    onOpenDrawer: () => void;
    onOpenSearch: () => void;
    notifications: InAppNotification[];
    unreadCount: number;
};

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
            data-shell="search-button"
            icon={<ShellIcon name="search" className="size-4" />}
            iconPosition="start"
            className="w-full justify-start !font-normal !text-foreground-muted max-sm:w-10 max-sm:!px-0 sm:!pr-2.5 sm:!pl-4"
        >
            <span className="max-sm:sr-only sm:flex-1 sm:text-left">Buscar ou executar um comando…</span>
            <span aria-hidden="true" className="ml-auto hidden gap-1 sm:flex" data-shell="search-shortcut">
                {shortcut.label.map((key) => (
                    <kbd
                        key={key}
                        className="grid h-6 min-w-6 place-items-center rounded-md bg-foreground/8 px-1.5 font-mono text-xs font-medium text-foreground-muted"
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

const BAR =
    'sticky top-0 z-30 flex h-16 min-w-0 items-center gap-2 border-b border-border/70 px-3 sm:gap-3 sm:px-6 lg:grid lg:gap-6 lg:px-8 print:hidden';

/** The search is centred between two equal sides. */
const PLAIN =
    'lg:grid-cols-[minmax(0,1fr)_minmax(0,30rem)_minmax(0,1fr)] xl:grid-cols-[minmax(0,1fr)_minmax(0,35rem)_minmax(0,1fr)]';

/** The right side keeps room for the longest words of the assistant's pill, so the search never moves. */
const WITH_ASSISTANT =
    'lg:grid-cols-[minmax(0,1fr)_24rem] xl:grid-cols-[minmax(0,1fr)_minmax(0,20rem)_24rem] min-[90rem]:grid-cols-[minmax(0,1fr)_minmax(0,25rem)_24rem] min-[110rem]:grid-cols-[minmax(0,1fr)_minmax(0,35rem)_minmax(24rem,1fr)]';

/**
 * Top bar (one 40 px row over a blurred page tint, so what scrolls under it never reads through):
 * where you are on the left, the search trigger in the middle, then the assistant, the bell and the
 * primary "Novo" menu. Below `lg` the Menu button replaces the trail.
 */
export function TopBar({ notifications, unreadCount, ...actions }: TopBarProps) {
    const { url, sections } = useShellProps();
    const crumbs = crumbsOf(placeOf(sections, currentPathOf(url)));
    const assisted = hasAssistant(sections);
    return (
        <header data-shell="topbar" className={cn(BAR, assisted ? WITH_ASSISTANT : PLAIN)}>
            <MenuButton {...actions} />
            <Breadcrumb crumbs={crumbs} className={cn('hidden', assisted ? 'xl:block' : 'lg:block')} />
            <div className="min-w-0 flex-1 max-sm:flex-none">
                <SearchButton onOpenSearch={actions.onOpenSearch} />
            </div>
            <div className="flex shrink-0 items-center justify-end gap-2 max-sm:ml-auto sm:gap-3">
                <AssistantPill />
                <NotificationBell notifications={notifications} unreadCount={unreadCount} />
                <NewMenu links={availableQuickLinks(sections)} />
            </div>
        </header>
    );
}
