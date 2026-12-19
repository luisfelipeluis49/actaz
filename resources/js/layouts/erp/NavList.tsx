import { Link } from '@inertiajs/react';

import { cn } from '../../components/ui';
import type { NavItem, NavSection } from './nav';

type NavListProps = {
    sections: NavSection[];
    currentUrl: string;
    /** Called after a link is chosen (the drawer closes itself). */
    onNavigate?: () => void;
    className?: string;
};

function isCurrent(href: string, currentUrl: string): boolean {
    return currentUrl.split(/[?#]/)[0] === href;
}

function NavLink({ item, current, onNavigate }: { item: NavItem; current: boolean; onNavigate?: () => void }) {
    return (
        <Link
            href={item.href}
            onClick={onNavigate}
            aria-current={current ? 'page' : undefined}
            className={cn(
                'ax-focus-ring block rounded-control px-3 py-1.5 text-sm transition-colors',
                current ? 'bg-primary font-medium text-primary-foreground' : 'text-foreground hover:bg-surface-subtle',
            )}
        >
            {item.label}
        </Link>
    );
}

/** The permission-filtered ERP navigation, shared by the desktop sidebar and the mobile drawer. */
export function NavList({ sections, currentUrl, onNavigate, className }: NavListProps) {
    return (
        <nav aria-label="Navegação principal" className={cn('space-y-6 px-3 py-4', className)}>
            {sections.map((section) => (
                <div key={section.title}>
                    <h2 className="mb-2 px-3 text-xs font-semibold tracking-wider text-foreground-muted uppercase">
                        {section.title}
                    </h2>
                    <ul className="space-y-1">
                        {section.items.map((item) => (
                            <li key={item.href}>
                                <NavLink
                                    item={item}
                                    current={isCurrent(item.href, currentUrl)}
                                    onNavigate={onNavigate}
                                />
                            </li>
                        ))}
                    </ul>
                </div>
            ))}
        </nav>
    );
}
