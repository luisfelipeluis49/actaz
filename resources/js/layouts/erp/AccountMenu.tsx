import { Link, router } from '@inertiajs/react';
import { type KeyboardEvent, type RefObject, useEffect, useId, useRef, useState } from 'react';

import { useSurface } from '../../components/motion/useSurface';
import { ThemeToggle } from '../../components/ui';
import { ptBR } from '../../i18n/pt-BR';
import { ACCOUNT_PATH } from './nav';
import { NavIcon } from './NavIcons';

export type ShellUser = { name: string; email: string } | undefined;

function initials(name: string | undefined): string {
    const parts = (name ?? '').trim().split(/\s+/).filter(Boolean);
    const letters = parts.length > 1 ? [parts[0], parts[parts.length - 1]] : parts.slice(0, 1);
    return letters.map((part) => part.charAt(0).toUpperCase()).join('') || '?';
}

function useDismiss(rootRef: RefObject<HTMLElement | null>, open: boolean, close: () => void) {
    useEffect(() => {
        if (!open) return undefined;
        const onPointerDown = (event: Event) => {
            if (!rootRef.current?.contains(event.target as Node)) close();
        };
        document.addEventListener('pointerdown', onPointerDown);
        return () => document.removeEventListener('pointerdown', onPointerDown);
    }, [rootRef, open, close]);
}

const ITEM =
    'ax-focus-ring flex h-9 w-full items-center gap-2.5 rounded-[10px] px-2.5 text-sm text-foreground hover:bg-surface-subtle';

/** The avatar stays in place beside the panel that grows out of it. */
const fromAvatar = (panel: HTMLElement) => ({
    from: panel.parentElement?.querySelector<HTMLElement>(`[aria-controls="${panel.id}"]`),
    keep: true,
});

function MenuPanel({ id, user, onClose }: { id: string; user: ShellUser; onClose: () => void }) {
    const ref = useRef<HTMLDivElement>(null);
    useSurface(ref, fromAvatar);
    return (
        <div
            ref={ref}
            id={id}
            role="group"
            aria-label="Menu da conta"
            className="absolute bottom-0 left-full z-40 ml-3 w-64 rounded-2xl border border-border bg-surface text-foreground shadow-elev-2"
        >
            <MenuItems user={user} onClose={onClose} />
        </div>
    );
}

function MenuItems({ user, onClose }: { user: ShellUser; onClose: () => void }) {
    return (
        <div data-morph className="space-y-1 p-1.5">
            <div className="border-b border-border px-2.5 pt-1.5 pb-2.5">
                <p className="truncate text-sm font-medium">{user?.name ?? 'Usuário'}</p>
                <p className="truncate text-xs text-foreground-muted">{user?.email ?? ''}</p>
            </div>
            <Link href={ACCOUNT_PATH} onClick={onClose} className={ITEM}>
                <NavIcon name="user" />
                Minha conta e 2FA
            </Link>
            <div className="flex items-center justify-between gap-2 px-2.5 py-1.5">
                <span className="text-sm">Tema</span>
                <ThemeToggle showLabels={false} />
            </div>
            <button type="button" onClick={() => router.post('/logout')} className={ITEM}>
                <NavIcon name="logout" />
                {ptBR.auth.logout}
            </button>
        </div>
    );
}

/** Rail footer: the signed-in user's avatar, opening a small menu (account and 2FA, theme, sign out). */
export function AccountMenu({ user }: { user: ShellUser }) {
    const [open, setOpen] = useState(false);
    const rootRef = useRef<HTMLDivElement>(null);
    const panelId = `account-menu-${useId().replace(/:/g, '')}`;
    useDismiss(rootRef, open, () => setOpen(false));
    const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
        if (event.key !== 'Escape' || !open) return;
        event.stopPropagation();
        setOpen(false);
        rootRef.current?.querySelector<HTMLElement>('[aria-controls]')?.focus();
    };
    return (
        <div ref={rootRef} onKeyDown={onKeyDown} className="relative print:hidden">
            {open && <MenuPanel id={panelId} user={user} onClose={() => setOpen(false)} />}
            <button
                type="button"
                aria-label={`Menu da conta de ${user?.name ?? 'usuário'}, ${initials(user?.name)}`}
                title={user?.name}
                aria-expanded={open}
                aria-controls={panelId}
                onClick={() => setOpen(!open)}
                className="ax-focus-ring grid size-10 place-items-center rounded-full bg-highlight text-xs font-semibold text-highlight-foreground ring-2 ring-white/15 transition-transform hover:scale-105"
            >
                {initials(user?.name)}
            </button>
        </div>
    );
}
