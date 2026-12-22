import { type MouseEvent, useRef } from 'react';

import { ModalContent, useCloseEvents, useDialogGlassMode, useModal } from '../../components/ui/Dialog';
import { CloseIcon } from '../../components/ui/icons';
import type { NavSection } from './nav';
import type { NavCounts } from './NavList';
import { type ShellUser, SidebarContent } from './Sidebar';

type DrawerProps = {
    id: string;
    open: boolean;
    onClose: () => void;
    firmName: string;
    sections: NavSection[];
    currentUrl: string;
    user: ShellUser;
    counts?: NavCounts;
};

function CloseButton({ onClose }: { onClose: () => void }) {
    return (
        <button
            type="button"
            onClick={onClose}
            aria-label="Fechar menu"
            className="ax-focus-ring -mr-1 rounded-control p-1.5 text-foreground-muted hover:bg-surface-subtle hover:text-foreground"
        >
            <CloseIcon className="size-5" />
        </button>
    );
}

/**
 * Navigation drawer below `lg`: a native modal <dialog>, so the page behind is inert (focus stays
 * inside), Escape closes it and focus returns to the Menu button. A backdrop click or choosing a
 * link also closes it. Same content as the sidebar, on a frosted dialog surface.
 */
export function MobileDrawer({ id, open, onClose, firmName, sections, currentUrl, user, counts }: DrawerProps) {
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
                <ModalContent className="h-full">
                    <SidebarContent
                        {...{ firmName, sections, currentUrl, user, counts }}
                        onNavigate={onClose}
                        header={<CloseButton onClose={onClose} />}
                    />
                </ModalContent>
            )}
        </dialog>
    );
}
