import { type MouseEvent, useRef } from 'react';

import { useCloseEvents, useDialogGlassMode, useModal } from '../../components/ui/Dialog';
import { CloseIcon } from '../../components/ui/icons';
import type { NavSection } from './nav';
import { NavList } from './NavList';
import { Brand, type ShellUser, UserFooter } from './Sidebar';

type DrawerProps = {
    id: string;
    open: boolean;
    onClose: () => void;
    firmName: string;
    sections: NavSection[];
    currentUrl: string;
    user: ShellUser;
};

function DrawerHeader({ firmName, onClose }: { firmName: string; onClose: () => void }) {
    return (
        <div className="flex items-start justify-between gap-3 border-b border-border px-5 py-4">
            <Brand firmName={firmName} />
            <button
                type="button"
                onClick={onClose}
                aria-label="Fechar menu"
                className="ax-focus-ring -mr-1 rounded-control p-1.5 text-foreground-muted hover:bg-surface-subtle hover:text-foreground"
            >
                <CloseIcon className="size-5" />
            </button>
        </div>
    );
}

/**
 * Navigation drawer below `lg`: a native modal <dialog>, so the page behind is inert (focus stays
 * inside), Escape closes it and focus returns to the Menu button. A backdrop click or choosing a
 * link also closes it. Glass chrome without a WebGL slot, like the other transient surfaces.
 */
export function MobileDrawer({ id, open, onClose, firmName, sections, currentUrl, user }: DrawerProps) {
    const ref = useRef<HTMLDialogElement>(null);
    useModal(ref, open);
    useCloseEvents(ref, onClose, open);
    const onBackdrop = (event: MouseEvent<HTMLDialogElement>) => {
        if (event.target === event.currentTarget) onClose();
    };
    return (
        <dialog
            ref={ref}
            id={id}
            aria-label="Menu de navegação"
            data-glass="frosted"
            data-glass-mode={useDialogGlassMode()}
            data-shell="drawer"
            onClick={onBackdrop}
            className="ax-glass m-0 h-dvh max-h-dvh w-[min(20rem,calc(100%-3rem))] max-w-none rounded-none rounded-r-panel p-0 backdrop:bg-black/40 lg:hidden print:hidden"
        >
            {open && (
                <div className="flex h-full flex-col">
                    <DrawerHeader firmName={firmName} onClose={onClose} />
                    <NavList
                        sections={sections}
                        currentUrl={currentUrl}
                        onNavigate={onClose}
                        className="min-h-0 flex-1 overflow-y-auto"
                    />
                    <UserFooter user={user} />
                </div>
            )}
        </dialog>
    );
}
