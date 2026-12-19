import { Link } from '@inertiajs/react';
import { type MouseEvent, useEffect, useRef } from 'react';

import { buttonClasses, cn } from '../ui';
import { useCloseEvents, useDialogGlassMode, useModal } from '../ui/Dialog';
import { CloseIcon } from '../ui/icons';
import { DEMO_HREF, DEMO_LABEL, NAV_LINKS } from './content';

/** True when `href` is the current page (`/` only matches the home page itself). */
export function isCurrent(href: string, url: string): boolean {
    const path = url.split(/[?#]/)[0] || '/';
    return href === '/' ? path === '/' : path === href || path.startsWith(`${href}/`);
}

type NavProps = { url: string; onNavigate?: () => void; className?: string; linkClassName?: string };

export function NavLinks({ url, onNavigate, className, linkClassName }: NavProps) {
    return (
        <ul className={className}>
            {NAV_LINKS.map((link) => (
                <li key={link.href}>
                    <Link
                        href={link.href}
                        onClick={onNavigate}
                        aria-current={isCurrent(link.href, url) ? 'page' : undefined}
                        className={cn(
                            'ax-focus-ring rounded-control text-foreground-muted transition-colors hover:text-foreground aria-[current=page]:text-foreground',
                            linkClassName,
                        )}
                    >
                        {link.label}
                    </Link>
                </li>
            ))}
        </ul>
    );
}

export function HeaderActions({ loginUrl, className }: { loginUrl: string; className?: string }) {
    return (
        <div className={cn('flex items-center gap-2', className)}>
            <a href={loginUrl} className={buttonClasses('ghost', 'md')}>
                Entrar
            </a>
            <Link href={DEMO_HREF} className={buttonClasses('primary', 'md')}>
                {DEMO_LABEL}
            </Link>
        </div>
    );
}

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

/**
 * Mobile menu: a native modal <dialog> (inert page, Escape closes, focus returns to the Menu
 * button), the same pattern as the ERP drawer. Glass chrome without a WebGL slot.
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
            data-glass="frosted"
            data-glass-mode={useDialogGlassMode()}
            data-marketing="drawer"
            onClick={onBackdrop}
            className="ax-glass m-0 ml-auto h-dvh max-h-dvh w-[min(20rem,calc(100%-3rem))] max-w-none rounded-none rounded-l-panel p-0 backdrop:bg-black/40 lg:hidden"
        >
            {open && <DrawerBody url={url} loginUrl={loginUrl} onClose={onClose} />}
        </dialog>
    );
}

function DrawerBody({ url, loginUrl, onClose }: { url: string; loginUrl: string; onClose: () => void }) {
    return (
        <div className="flex h-full flex-col gap-6 p-5">
            <div className="flex items-center justify-between">
                <span className="font-serif text-2xl text-foreground">ActaZ</span>
                <button
                    type="button"
                    onClick={onClose}
                    aria-label="Fechar menu"
                    className="ax-focus-ring rounded-control p-1.5 text-foreground-muted hover:bg-surface-subtle hover:text-foreground"
                >
                    <CloseIcon className="size-5" />
                </button>
            </div>
            <nav aria-label="Navegação do site">
                <NavLinks
                    url={url}
                    onNavigate={onClose}
                    className="flex flex-col gap-1"
                    linkClassName="block px-3 py-2.5 text-lg"
                />
            </nav>
            <HeaderActions loginUrl={loginUrl} className="mt-auto flex-col items-stretch" />
        </div>
    );
}
