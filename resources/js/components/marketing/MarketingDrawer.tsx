import { Link } from '@inertiajs/react';
import { type MouseEvent, useEffect, useRef } from 'react';

import { useCloseEvents, useModal } from '../ui/Dialog';
import { CloseIcon } from '../ui/icons';
import { Brand } from './Brand';
import { DEMO_HREF, DEMO_LABEL } from './content';
import { isActiveItem, NAV_ITEMS, type NavItem } from './nav-data';

type DrawerProps = { id: string; open: boolean; onClose: () => void; url: string; loginUrl: string };

/** The drawer is hidden from `lg` up; close it there so the page never stays inert behind it. */
function useCloseAtDesktop(open: boolean, onClose: () => void) {
    useEffect(() => {
        if (!open || typeof window.matchMedia !== 'function') return undefined;
        const query = window.matchMedia('(min-width: 1024px)');
        const onChange = () => {
            if (query.matches) onClose();
        };
        onChange();
        query.addEventListener('change', onChange);
        return () => query.removeEventListener('change', onChange);
    }, [open, onClose]);
}

const itemClass = 'block rounded-lg px-3 py-2.5 text-lg text-(--mk-salvia) no-underline hover:bg-white/10';

function DrawerGroup({ item, onClose }: { item: NavItem; onClose: () => void }) {
    return (
        <details className="group">
            <summary
                className={`${itemClass} flex cursor-pointer list-none items-center justify-between [&::-webkit-details-marker]:hidden`}
            >
                {item.label}
                <span aria-hidden="true" className="ax-motion text-xl transition-transform group-open:rotate-45">
                    +
                </span>
            </summary>
            <div className="ml-3 flex flex-col gap-0.5 border-l border-(--mk-rule-dark) pb-2 pl-3">
                {item.columns
                    ?.flatMap((column) => column.links)
                    .map((link) => (
                        <Link
                            key={`${link.href}-${link.label}`}
                            href={link.href}
                            onClick={onClose}
                            className="rounded-md px-2 py-1.5 text-base text-(--mk-muted-dark) no-underline hover:text-(--mk-lime)"
                        >
                            {link.label}
                        </Link>
                    ))}
            </div>
        </details>
    );
}

function DrawerLink({ item, url, onClose }: { item: NavItem; url: string; onClose: () => void }) {
    const active = isActiveItem(item.id, url);
    return (
        <Link
            href={item.href ?? '/'}
            onClick={onClose}
            aria-current={active ? 'page' : undefined}
            className={`${itemClass} aria-[current=page]:text-(--mk-lime)`}
        >
            {item.label}
        </Link>
    );
}

function DrawerBody({ url, loginUrl, onClose }: { url: string; loginUrl: string; onClose: () => void }) {
    return (
        <div className="flex h-full flex-col gap-6 overflow-y-auto p-5">
            <div className="flex items-center justify-between">
                <Brand current={url === '/'} onNavigate={onClose} />
                <button
                    type="button"
                    onClick={onClose}
                    aria-label="Fechar menu"
                    className="rounded-lg p-2 text-(--mk-muted-dark) hover:bg-white/10 hover:text-white"
                >
                    <CloseIcon className="size-5" />
                </button>
            </div>
            <nav aria-label="Navegação do site" className="flex flex-col gap-0.5">
                {NAV_ITEMS.map((item) =>
                    item.columns ? (
                        <DrawerGroup key={item.id} item={item} onClose={onClose} />
                    ) : (
                        <DrawerLink key={item.id} item={item} url={url} onClose={onClose} />
                    ),
                )}
            </nav>
            <div className="mt-auto flex flex-col gap-2">
                <a href={loginUrl} className="mk-btn-ghost min-h-12">
                    Entrar
                </a>
                <Link href={DEMO_HREF} onClick={onClose} className="mk-btn mk-btn-lime">
                    {DEMO_LABEL}
                </Link>
            </div>
        </div>
    );
}

/**
 * Mobile menu: a native modal <dialog> (inert page, Escape closes, focus returns to the Menu
 * button), the same pattern as the ERP drawer.
 */
export function MarketingDrawer({ id, open, onClose, url, loginUrl }: DrawerProps) {
    const ref = useRef<HTMLDialogElement>(null);
    useModal(ref, open);
    useCloseEvents(ref, onClose, open);
    useCloseAtDesktop(open, onClose);
    const onBackdrop = (event: MouseEvent<HTMLDialogElement>) => {
        if (event.target === event.currentTarget) onClose();
    };
    return (
        <dialog
            ref={ref}
            id={id}
            aria-label="Menu do site"
            data-marketing="drawer"
            onClick={onBackdrop}
            className="m-0 ml-auto h-dvh max-h-dvh w-[min(22rem,calc(100%-3rem))] max-w-none bg-(--mk-noite) p-0 text-(--mk-salvia) backdrop:bg-black/50 lg:hidden"
        >
            {open && <DrawerBody url={url} loginUrl={loginUrl} onClose={onClose} />}
        </dialog>
    );
}
