import { Link } from '@inertiajs/react';
import { useLayoutEffect, useRef } from 'react';

import { cascade, Thumb, type ThumbTrail } from '../../components/motion';
import { cn } from '../../components/ui';
import type { NavItem, NavSection } from './nav';
import { NavIcon } from './NavIcons';
import { placeOf } from './place';

/** Per-link counters shown on the right of a row (e.g. unread notifications). */
export type NavCounts = Record<string, number>;

export function currentPathOf(currentUrl: string): string {
    return currentUrl.split(/[?#]/)[0] ?? '';
}

const ROW =
    'ax-focus-ring relative flex h-9 w-full items-center gap-2.5 rounded-[10px] px-2.5 text-left text-sm transition-colors';

/** The mark of the current page: it travels to the next link when the page changes. */
const MARK =
    'absolute inset-0 rounded-[10px] bg-surface-subtle shadow-[inset_0_0_0_1px_var(--ax-border)] dark:bg-foreground/8';

/** The link the page belongs to, and whether it is that very page (or a detail under it). */
type Active = { href: string; exact: boolean } | null;

type LinkProps = {
    item: NavItem;
    active: Active;
    trail: ThumbTrail;
    count?: number;
    onNavigate?: () => void;
    nested?: boolean;
};

function Count({ value, current }: { value: number; current: boolean }) {
    if (value <= 0) return null;
    return (
        <span
            className={cn(
                'relative ml-auto shrink-0 rounded-md px-1.5 font-mono text-xs tabular-nums transition-colors',
                current ? 'bg-highlight text-highlight-foreground' : 'text-foreground-muted',
            )}
        >
            {value > 99 ? '99+' : value}
        </span>
    );
}

function NavLink({ item, active, trail, count = 0, onNavigate, nested }: LinkProps) {
    const current = active !== null && item.href === active.href;
    return (
        <Link
            href={item.href ?? '#'}
            prefetch="hover"
            onClick={onNavigate}
            aria-current={current ? (active.exact ? 'page' : 'true') : undefined}
            className={cn(
                ROW,
                current
                    ? 'font-medium text-foreground'
                    : 'text-foreground-muted hover:bg-surface-subtle hover:text-foreground',
                nested && 'h-8 pl-3',
            )}
        >
            {current && <Thumb trail={trail} className={MARK} />}
            {item.icon && !nested && <NavIcon name={item.icon} className="relative size-[18px] shrink-0" />}
            <span className="relative min-w-0 flex-1 truncate">{item.label}</span>
            <Count value={count} current={current} />
        </Link>
    );
}

type GroupProps = Omit<LinkProps, 'count' | 'nested'> & { counts: NavCounts };

/** A labelled group: mono caption, then its links on a tree line (always visible, never folded). */
function NavGroup({ item, counts, ...link }: GroupProps) {
    return (
        <li className="pt-4">
            <p className="flex items-center gap-2 px-2.5 pb-1.5 font-mono text-[11px] tracking-[0.08em] text-foreground-muted uppercase">
                {item.icon && <NavIcon name={item.icon} className="size-3.5" />}
                {item.label}
            </p>
            <ul className="ml-[18px] space-y-0.5 border-l border-border pl-2">
                {item.children?.map((child) => (
                    <li key={child.href}>
                        <NavLink {...link} item={child} count={counts[child.href ?? '']} nested />
                    </li>
                ))}
            </ul>
        </li>
    );
}

type PanelProps = Omit<GroupProps, 'item'> & {
    section: NavSection;
    id: string;
    tabId: string;
    shown: boolean;
};

/** One module's links; inactive modules stay in the DOM (hidden), and arrive link by link when chosen. */
function ModulePanel({ section, id, tabId, shown, counts, ...link }: PanelProps) {
    const links = section.items.filter((item) => !item.children);
    const groups = section.items.filter((item) => item.children);
    const ref = useRef<HTMLDivElement>(null);
    const wasShown = useRef(shown);
    useLayoutEffect(() => {
        if (shown && !wasShown.current && ref.current) cascade(ref.current);
        wasShown.current = shown;
    }, [shown]);
    return (
        <div ref={ref} id={id} role="tabpanel" aria-labelledby={tabId} hidden={!shown}>
            <ul className="space-y-0.5">
                {links.map((item) => (
                    <li key={item.href}>
                        <NavLink {...link} item={item} count={counts[item.href ?? '']} />
                    </li>
                ))}
                {groups.map((item) => (
                    <NavGroup key={item.label} {...link} item={item} counts={counts} />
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
    const place = placeOf(sections, currentPathOf(currentUrl));
    const active = place && { href: place.link.href, exact: place.exact };
    const trail: ThumbTrail = useRef(null);
    return (
        <nav aria-label="Navegação principal" className={cn('px-3 pb-3', className)}>
            {sections.map((section) => (
                <ModulePanel
                    key={section.id}
                    {...{ section, active, trail, counts, onNavigate }}
                    id={`${idPrefix}-panel-${section.id}`}
                    tabId={`${idPrefix}-tab-${section.id}`}
                    shown={section.id === activeModule}
                />
            ))}
        </nav>
    );
}
