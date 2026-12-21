import { Link } from '@inertiajs/react';
import { type FocusEvent, type KeyboardEvent, type RefObject, useCallback, useEffect, useState } from 'react';

import { cn } from '../ui';
import { DEMO_HREF, DEMO_LABEL } from './content';
import { isActiveItem, NAV_ITEMS, type NavColumn, type NavItem } from './nav-data';

export const panelId = (id: string) => `mk-panel-${id}`;

/**
 * Disclosure state of the desktop mega-menu: one panel open at a time. Closes on Escape (focus
 * returns to the button), on a click outside, when focus leaves the header and on navigation.
 * Every listener lives in an effect or a handler, so server rendering never touches the DOM.
 */
export function useMenuDisclosure(url: string, rootRef: RefObject<HTMLElement | null>) {
    const [openId, setOpenId] = useState<string | null>(null);
    useEffect(() => setOpenId(null), [url]);
    useEffect(() => {
        if (!openId) return undefined;
        const onPointer = (event: PointerEvent) => {
            if (!rootRef.current?.contains(event.target as Node)) setOpenId(null);
        };
        document.addEventListener('pointerdown', onPointer);
        return () => document.removeEventListener('pointerdown', onPointer);
    }, [openId, rootRef]);
    const toggle = useCallback((id: string) => setOpenId((current) => (current === id ? null : id)), []);
    const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
        if (event.key !== 'Escape' || !openId) return;
        event.stopPropagation();
        rootRef.current?.querySelector<HTMLElement>(`[data-menu-button="${openId}"]`)?.focus();
        setOpenId(null);
    };
    const onBlur = (event: FocusEvent<HTMLElement>) => {
        if (openId && !event.currentTarget.contains(event.relatedTarget as Node | null)) setOpenId(null);
    };
    return { openId, toggle, onKeyDown, onBlur };
}

function Chevron() {
    return (
        <svg
            aria-hidden="true"
            width="12"
            height="12"
            viewBox="0 0 12 12"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.6"
        >
            <path d="M3 4.5l3 3 3-3" />
        </svg>
    );
}

type ItemProps = { item: NavItem; url: string; open: boolean; onToggle: (id: string) => void };

function NavEntry({ item, url, open, onToggle }: ItemProps) {
    const active = isActiveItem(item.id, url);
    if (!item.columns) {
        return (
            <Link
                href={item.href ?? '/'}
                aria-current={active ? 'page' : undefined}
                data-active={active}
                className="mk-nav-item"
            >
                {item.label}
            </Link>
        );
    }
    return (
        <button
            type="button"
            data-menu-button={item.id}
            data-active={active || open}
            aria-expanded={open}
            aria-controls={panelId(item.id)}
            onClick={() => onToggle(item.id)}
            className="mk-nav-item"
        >
            {item.label}
            <Chevron />
        </button>
    );
}

type NavProps = { url: string; openId: string | null; onToggle: (id: string) => void };

/** The top-level menu: links for Clientes and Segurança, disclosure buttons for the panels. */
export function DesktopNav({ url, openId, onToggle }: NavProps) {
    return (
        <nav aria-label="Navegação principal" className="hidden flex-auto lg:block">
            <ul className="m-0 flex list-none flex-wrap gap-0.5 p-0">
                {NAV_ITEMS.map((item) => (
                    <li key={item.id}>
                        <NavEntry item={item} url={url} open={openId === item.id} onToggle={onToggle} />
                    </li>
                ))}
            </ul>
        </nav>
    );
}

function PanelColumn({ column }: { column: NavColumn }) {
    return (
        <div className="flex flex-col gap-1">
            <span className="mb-1.5 border-b border-(--mk-border) px-3 pb-2 text-sm text-(--mk-muted)">
                {column.heading}
            </span>
            {column.links.map((link) => (
                <Link key={`${link.href}-${link.label}`} href={link.href} className="mk-panel-link">
                    <span className="flex items-center gap-2 font-semibold">
                        {link.label}
                        {link.isNew && (
                            <span className="rounded-full bg-(--mk-surface) px-2 py-0.5 text-[11px] font-semibold text-(--mk-floresta)">
                                Novo
                            </span>
                        )}
                    </span>
                    <span className="text-sm text-(--mk-muted)">{link.description}</span>
                </Link>
            ))}
        </div>
    );
}

/** Mega-menu panels: always in the DOM (crawlable links), `hidden` until their button opens them. */
export function MenuPanels({ openId, className }: { openId: string | null; className?: string }) {
    return (
        <>
            {NAV_ITEMS.filter((item) => item.columns).map((item) => (
                <div
                    key={item.id}
                    id={panelId(item.id)}
                    hidden={openId !== item.id}
                    className={cn('mk-panel', className)}
                >
                    <div className="mk-wrap grid grid-cols-[repeat(auto-fit,minmax(240px,1fr))] gap-8 pt-9 pb-10">
                        {item.columns?.map((column) => (
                            <PanelColumn key={column.heading} column={column} />
                        ))}
                    </div>
                </div>
            ))}
        </>
    );
}

export function HeaderActions({ loginUrl, className }: { loginUrl: string; className?: string }) {
    return (
        <div className={cn('items-center gap-2', className)}>
            <a href={loginUrl} className="mk-nav-item">
                Entrar
            </a>
            <Link href={DEMO_HREF} className="mk-btn mk-btn-lime min-h-11 px-5">
                {DEMO_LABEL}
            </Link>
        </div>
    );
}
