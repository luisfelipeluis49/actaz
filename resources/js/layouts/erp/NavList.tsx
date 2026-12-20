import { Link } from '@inertiajs/react';

import { cn } from '../../components/ui';
import type { NavItem, NavSection } from './nav';
import { NavIcon } from './NavIcons';

/** Per-link counters shown on the right of a row (e.g. unread notifications). */
export type NavCounts = Record<string, number>;

export function currentPathOf(currentUrl: string): string {
    return currentUrl.split(/[?#]/)[0] ?? '';
}

const ROW =
    'ax-focus-ring flex h-9 w-full items-center gap-2.5 rounded-[10px] px-2.5 text-left text-sm transition-colors';

const CURRENT =
    'bg-surface-subtle font-medium text-foreground shadow-[inset_0_0_0_1px_var(--ax-border)] dark:bg-foreground/8';

type LinkProps = { item: NavItem; path: string; count?: number; onNavigate?: () => void; nested?: boolean };

function Count({ value, current }: { value: number; current: boolean }) {
    if (value <= 0) return null;
    return (
        <span
            className={cn(
                'ml-auto shrink-0 rounded-md px-1.5 font-mono text-xs tabular-nums',
                current ? 'bg-highlight text-highlight-foreground' : 'text-foreground-muted',
            )}
        >
            {value > 99 ? '99+' : value}
        </span>
    );
}

function NavLink({ item, path, count = 0, onNavigate, nested }: LinkProps) {
    const current = item.href === path;
    return (
        <Link
            href={item.href ?? '#'}
            prefetch="hover"
            onClick={onNavigate}
            aria-current={current ? 'page' : undefined}
            className={cn(
                ROW,
                current ? CURRENT : 'text-foreground-muted hover:bg-surface-subtle hover:text-foreground',
                nested && 'h-8 pl-3',
            )}
        >
            {item.icon && !nested && <NavIcon name={item.icon} className="size-[18px] shrink-0" />}
            <span className="min-w-0 flex-1 truncate">{item.label}</span>
            <Count value={count} current={current} />
        </Link>
    );
}

type GroupProps = { item: NavItem; path: string; counts: NavCounts; onNavigate?: () => void };

/** A labelled group: mono caption, then its links on a tree line (always visible, never folded). */
function NavGroup({ item, path, counts, onNavigate }: GroupProps) {
    return (
        <li className="pt-4">
            <p className="flex items-center gap-2 px-2.5 pb-1.5 font-mono text-[11px] tracking-[0.08em] text-foreground-muted uppercase">
                {item.icon && <NavIcon name={item.icon} className="size-3.5" />}
                {item.label}
            </p>
            <ul className="ml-[18px] space-y-0.5 border-l border-border pl-2">
                {item.children?.map((child) => (
                    <li key={child.href}>
                        <NavLink
                            item={child}
                            path={path}
                            count={counts[child.href ?? '']}
                            onNavigate={onNavigate}
                            nested
                        />
                    </li>
                ))}
            </ul>
        </li>
    );
}

type PanelProps = {
    section: NavSection;
    path: string;
    counts: NavCounts;
    onNavigate?: () => void;
    id: string;
    tabId: string;
    active: boolean;
};

/** One module's links; inactive modules stay in the DOM (hidden) so switching is instant. */
function ModulePanel({ section, path, counts, onNavigate, id, tabId, active }: PanelProps) {
    const links = section.items.filter((item) => !item.children);
    const groups = section.items.filter((item) => item.children);
    return (
        <div id={id} role="tabpanel" aria-labelledby={tabId} hidden={!active}>
            <ul className="space-y-0.5">
                {links.map((item) => (
                    <li key={item.href}>
                        <NavLink item={item} path={path} count={counts[item.href ?? '']} onNavigate={onNavigate} />
                    </li>
                ))}
                {groups.map((item) => (
                    <NavGroup key={item.label} {...{ item, path, counts, onNavigate }} />
                ))}
            </ul>
        </div>
    );
}

type NavListProps = {
    sections: NavSection[];
    currentUrl: string;
    activeModule: string;
    idPrefix: string;
    counts: NavCounts;
    onNavigate?: () => void;
    className?: string;
};

/** The permission-filtered ERP navigation for the module panel (desktop sidebar and drawer). */
export function NavList({ sections, currentUrl, activeModule, idPrefix, counts, onNavigate, className }: NavListProps) {
    const path = currentPathOf(currentUrl);
    return (
        <nav aria-label="Navegação principal" className={cn('px-3 pb-3', className)}>
            {sections.map((section) => (
                <ModulePanel
                    key={section.id}
                    {...{ section, path, counts, onNavigate }}
                    id={`${idPrefix}-panel-${section.id}`}
                    tabId={`${idPrefix}-tab-${section.id}`}
                    active={section.id === activeModule}
                />
            ))}
        </nav>
    );
}
