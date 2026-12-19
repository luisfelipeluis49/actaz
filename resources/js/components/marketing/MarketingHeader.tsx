import { Link } from '@inertiajs/react';
import { useEffect, useId, useState } from 'react';

import { GlassSurface } from '../ui';
import { HeaderActions, MarketingDrawer, NavLinks } from './MarketingNav';

export function Brand() {
    return (
        <Link
            href="/"
            className="ax-focus-ring flex items-baseline gap-2 rounded-control"
            aria-label="ActaZ, página inicial"
        >
            <span className="font-serif text-3xl leading-none text-foreground">
                Acta<span className="text-accent italic">Z</span>
            </span>
        </Link>
    );
}

function MenuIcon() {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 24 24"
            className="size-5"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
        >
            <path d="M4 7h16M4 12h16M4 17h16" strokeLinecap="round" />
        </svg>
    );
}

/** Sticky liquid-glass chrome (glass only here and on hero cards, per design-system.md §4). */
export default function MarketingHeader({ url, loginUrl }: { url: string; loginUrl: string }) {
    const [open, setOpen] = useState(false);
    const drawerId = useId();
    useEffect(() => setOpen(false), [url]);
    return (
        <div className="sticky top-0 z-40 px-3 pt-3 sm:px-6">
            <GlassSurface
                as="header"
                radius={16}
                data-marketing="header"
                className="mx-auto flex max-w-6xl items-center justify-between gap-4 rounded-panel px-4 py-2.5 sm:px-6"
            >
                <Brand />
                <nav aria-label="Navegação principal" className="hidden lg:block">
                    <NavLinks
                        url={url}
                        className="flex items-center gap-1"
                        linkClassName="px-3 py-2 text-sm font-medium"
                    />
                </nav>
                <HeaderActions loginUrl={loginUrl} className="hidden lg:flex" />
                <button
                    type="button"
                    aria-controls={drawerId}
                    aria-expanded={open}
                    data-marketing="menu-button"
                    onClick={() => setOpen(true)}
                    className="ax-focus-ring inline-flex items-center gap-2 rounded-control px-3 py-2 text-sm font-medium text-foreground hover:bg-surface-subtle lg:hidden"
                >
                    <MenuIcon />
                    Menu
                </button>
            </GlassSurface>
            <MarketingDrawer id={drawerId} open={open} onClose={() => setOpen(false)} url={url} loginUrl={loginUrl} />
        </div>
    );
}
