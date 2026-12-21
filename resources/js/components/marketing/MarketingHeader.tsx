import { useEffect, useId, useRef, useState } from 'react';

import { Brand } from './Brand';
import { MarketingDrawer } from './MarketingDrawer';
import { DesktopNav, HeaderActions, MenuPanels, useMenuDisclosure } from './MarketingNav';

export type HeaderTone = 'solid' | 'clear';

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

type MenuButtonProps = { controls: string; expanded: boolean; onOpen: () => void };

/** Opens the mobile drawer; hidden from `lg` up, where the desktop menu shows. */
function MenuButton({ controls, expanded, onOpen }: MenuButtonProps) {
    return (
        <button
            type="button"
            aria-controls={controls}
            aria-expanded={expanded}
            data-marketing="menu-button"
            onClick={onOpen}
            className="mk-nav-item ml-auto lg:hidden"
        >
            <MenuIcon />
            Menu
        </button>
    );
}

type HeaderProps = { url: string; loginUrl: string; tone?: HeaderTone };

/**
 * Site header (canvas Header.dc.html). `tone="clear"` floats over a photo hero with a gradient
 * for contrast; `solid` is Noite. The mega-menu panels are disclosures, not ARIA menus.
 */
export default function MarketingHeader({ url, loginUrl, tone = 'solid' }: HeaderProps) {
    const [drawerOpen, setDrawerOpen] = useState(false);
    const drawerId = useId();
    const rootRef = useRef<HTMLElement>(null);
    const menu = useMenuDisclosure(url, rootRef);
    useEffect(() => setDrawerOpen(false), [url]);
    return (
        <header
            ref={rootRef}
            data-marketing="header"
            data-tone={tone}
            data-open={menu.openId !== null}
            onKeyDown={menu.onKeyDown}
            onBlur={menu.onBlur}
            className={`mk-header ${tone === 'clear' ? 'absolute inset-x-0 top-0 z-50' : ''}`}
        >
            <div className="mk-wrap flex min-h-19 max-w-[1240px] items-center gap-7 px-[clamp(20px,4vw,40px)] py-3.5">
                <Brand current={url.split(/[?#]/)[0] === '/'} />
                <DesktopNav url={url} openId={menu.openId} onToggle={menu.toggle} />
                <HeaderActions loginUrl={loginUrl} className="ml-auto hidden lg:flex" />
                <MenuButton controls={drawerId} expanded={drawerOpen} onOpen={() => setDrawerOpen(true)} />
            </div>
            <MenuPanels openId={menu.openId} />
            <MarketingDrawer
                id={drawerId}
                open={drawerOpen}
                onClose={() => setDrawerOpen(false)}
                url={url}
                loginUrl={loginUrl}
            />
        </header>
    );
}
