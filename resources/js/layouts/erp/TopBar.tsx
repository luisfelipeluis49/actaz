import { GlassSurface, ThemeToggle } from '../../components/ui';
import type { InAppNotification } from '../../i18n/notifications';
import { ShellIcon } from './icons';
import { NotificationBell } from './NotificationBell';

type TopBarProps = {
    firmName?: string;
    drawerId: string;
    drawerOpen: boolean;
    onOpenDrawer: () => void;
    onOpenSearch: () => void;
    notifications: InAppNotification[];
    unreadCount: number;
};

function MenuButton({
    drawerId,
    drawerOpen,
    onOpenDrawer,
}: Pick<TopBarProps, 'drawerId' | 'drawerOpen' | 'onOpenDrawer'>) {
    return (
        <button
            type="button"
            onClick={onOpenDrawer}
            aria-expanded={drawerOpen}
            aria-controls={drawerId}
            aria-haspopup="dialog"
            data-shell="menu-button"
            className="ax-focus-ring inline-flex shrink-0 items-center gap-1.5 rounded-control px-2.5 py-1.5 text-sm font-medium text-foreground hover:bg-surface-subtle lg:hidden"
        >
            <ShellIcon name="menu" />
            <span className="max-sm:sr-only">Menu</span>
        </button>
    );
}

/** Opens the command menu; the same menu also opens with ⌘K / Ctrl+K anywhere in the app. */
function SearchButton({ onOpenSearch }: { onOpenSearch: () => void }) {
    return (
        <button
            type="button"
            onClick={onOpenSearch}
            aria-keyshortcuts="Meta+K Control+K"
            aria-haspopup="dialog"
            data-shell="search-button"
            className="ax-focus-ring inline-flex shrink-0 items-center gap-2 rounded-control border border-border-strong bg-surface px-2.5 py-1.5 text-sm text-foreground-muted hover:text-foreground sm:min-w-52"
        >
            <ShellIcon name="search" className="size-4" />
            <span className="sr-only sm:not-sr-only sm:flex-1 sm:text-left">Buscar…</span>
            <kbd className="sr-only font-sans text-xs sm:not-sr-only">⌘K</kbd>
        </button>
    );
}

/**
 * Sticky glass top bar: Menu (below `lg`), firm name, search trigger, the theme switch and the
 * notification bell. The bell is rightmost so its end-aligned popover always fits at 320px.
 */
export function TopBar({ firmName, notifications, unreadCount, ...actions }: TopBarProps) {
    return (
        <GlassSurface
            as="header"
            level="frosted"
            radius={0}
            data-shell="topbar"
            className="sticky top-0 z-30 flex h-14 min-w-0 items-center gap-2 rounded-none border-x-0 border-t-0 px-3 sm:px-6 print:hidden"
        >
            <MenuButton {...actions} />
            <p className="min-w-0 flex-1 truncate text-sm font-medium text-foreground-muted">{firmName}</p>
            <SearchButton onOpenSearch={actions.onOpenSearch} />
            <ThemeToggle showLabels={false} className="shrink-0" />
            <NotificationBell notifications={notifications} unreadCount={unreadCount} />
        </GlassSurface>
    );
}
