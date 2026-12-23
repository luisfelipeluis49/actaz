import { type MouseEvent, type ReactNode, type RefObject, useEffect, useId, useLayoutEffect, useRef } from 'react';

import { followHeight } from '../motion/flow';
import { fold, grow, type GrowOptions, release } from '../motion/surface';
import { cn, focusFirst } from './cn';
import { type GlassMode, glassModeFor } from './GlassSurface';
import { CloseIcon } from './icons';

export type DialogSize = 'sm' | 'md' | 'lg';

export type DialogProps = {
    open: boolean;
    /** Called for Escape, the close button, a backdrop click (unless disabled) and form method="dialog". */
    onClose: () => void;
    title: ReactNode;
    description?: ReactNode;
    /** Action row (solid), e.g. Cancelar / Salvar buttons. */
    footer?: ReactNode;
    size?: DialogSize;
    /** Close when the backdrop is clicked. Default true; turn off for forms with unsaved data. */
    closeOnBackdrop?: boolean;
    /** While something is being sent: Escape, the backdrop and the close button do nothing. */
    busy?: boolean;
    /** Accessible name of the close button. */
    closeLabel?: string;
    className?: string;
    children?: ReactNode;
};

const SIZES: Record<DialogSize, string> = { sm: 'max-w-sm', md: 'max-w-lg', lg: 'max-w-3xl' };

type Close = () => void;

/** The surface follows its content: a longer form or fewer results never make it jump. */
function followContent(dialog: HTMLDialogElement) {
    const content = dialog.querySelector<HTMLElement>(':scope > [data-morph]');
    return content ? followHeight(dialog, content) : () => undefined;
}

const FIELDS = ':is(input:not([type="hidden"]), select, textarea):not(:disabled)';

/** A form starts at its first field, not at the "×" above it. */
function focusInside(dialog: HTMLElement) {
    const chosen = dialog.querySelector<HTMLElement>('[data-autofocus]');
    const field = chosen ?? dialog.querySelector<HTMLElement>(`[data-morph-scroll] ${FIELDS}`);
    if (field) field.focus();
    else focusFirst(dialog);
}

/**
 * Opens the dialog out of the control that was pressed (or `origin`), moves the focus in and gives
 * it back on close. Its content folds back through `ModalContent`.
 */
export function useModal(ref: RefObject<HTMLDialogElement | null>, open: boolean, origin?: () => GrowOptions['from']) {
    const restoreRef = useRef<HTMLElement | null>(null);
    const originRef = useRef(origin);
    useEffect(() => {
        const dialog = ref.current;
        if (!dialog || !open) return undefined;
        restoreRef.current = document.activeElement as HTMLElement | null;
        /* The mark of its last fold hides it: a hidden dialog cannot take the focus. */
        delete dialog.dataset.leaving;
        if (!dialog.open) dialog.showModal?.();
        focusInside(dialog);
        grow(dialog, { from: originRef.current?.() });
        const stop = followContent(dialog);
        return () => {
            stop();
            if (dialog.open) dialog.close();
            release(dialog);
            restoreRef.current?.focus?.();
        };
    }, [ref, open]);
}

/**
 * What a modal shows while it is open. As it goes, the dialog folds back into its control: the
 * layout effect's cleanup runs while the content is still in the document.
 */
export function ModalContent({ className, children }: { className?: string; children: ReactNode }) {
    const ref = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        const dialog = ref.current?.closest('dialog');
        return () => {
            if (dialog?.open) fold(dialog);
        };
    }, []);
    return (
        <div ref={ref} data-morph className={className}>
            {children}
        </div>
    );
}

export function useCloseEvents(ref: RefObject<HTMLDialogElement | null>, onClose: Close, open: boolean) {
    const latest = useRef(onClose);
    const isOpen = useRef(open);
    // Layout effect: updated before the modal's passive cleanup calls close(), whose `close`
    // event some engines dispatch synchronously.
    useLayoutEffect(() => {
        latest.current = onClose;
        isOpen.current = open;
    });
    useEffect(() => {
        const dialog = ref.current;
        if (!dialog) return undefined;
        // Escape fires `cancel`: keep the dialog open until the parent flips `open`.
        const onCancel = (event: Event) => {
            event.preventDefault();
            latest.current();
        };
        // A form with method="dialog" closes natively: report it, unless the parent closed it.
        const onNativeClose = () => {
            if (isOpen.current) latest.current();
        };
        dialog.addEventListener('cancel', onCancel);
        dialog.addEventListener('close', onNativeClose);
        return () => {
            dialog.removeEventListener('cancel', onCancel);
            dialog.removeEventListener('close', onNativeClose);
        };
    }, [ref]);
}

/**
 * `onClose`, ignored while busy. The keydown is stopped too: a browser may close on a repeated
 * Escape without asking through `cancel`.
 */
function useLockedClose(onClose: Close, busy: boolean): Close {
    useEffect(() => {
        if (!busy) return undefined;
        const block = (event: KeyboardEvent) => {
            if (event.key === 'Escape') event.preventDefault();
        };
        document.addEventListener('keydown', block, true);
        return () => document.removeEventListener('keydown', block, true);
    }, [busy]);
    return busy ? () => undefined : onClose;
}

function CloseButton({ label, onClose }: { label: string; onClose: Close }) {
    return (
        <button
            type="button"
            onClick={onClose}
            aria-label={label}
            className="ax-focus-ring -mr-1 rounded-control p-1.5 text-foreground-muted hover:bg-surface-subtle hover:text-foreground"
        >
            <CloseIcon className="size-5" />
        </button>
    );
}

type HeaderProps = {
    titleId: string;
    descriptionId?: string;
    title: ReactNode;
    description?: ReactNode;
    closeLabel: string;
    onClose: Close;
};

function DialogHeader({ titleId, descriptionId, title, description, closeLabel, onClose }: HeaderProps) {
    return (
        <header className="flex items-start justify-between gap-4 px-6 pt-5 pb-4">
            <div className="flex flex-col gap-1">
                <h2 id={titleId} className="font-serif text-2xl leading-tight text-foreground">
                    {title}
                </h2>
                {description && (
                    <p id={descriptionId} className="text-sm text-foreground-muted">
                        {description}
                    </p>
                )}
            </div>
            <CloseButton label={closeLabel} onClose={onClose} />
        </header>
    );
}

type DialogContentProps = Pick<DialogProps, 'title' | 'description' | 'footer' | 'children' | 'onClose'> & {
    ids: { titleId: string; descriptionId?: string };
    closeLabel: string;
};

/** Glass header, solid scrolling body, subtle footer. Rendered only while open. */
function DialogContent({ ids, title, description, footer, closeLabel, onClose, children }: DialogContentProps) {
    return (
        <>
            <DialogHeader {...ids} title={title} description={description} closeLabel={closeLabel} onClose={onClose} />
            {children && (
                <div
                    data-morph-scroll
                    className="max-h-[65vh] overflow-y-auto border-y border-border bg-surface px-6 py-5"
                >
                    {children}
                </div>
            )}
            {footer && (
                <footer className="flex flex-wrap justify-end gap-2 bg-surface-subtle px-6 py-4">{footer}</footer>
            )}
        </>
    );
}

/** Dialog chrome is CSS glass; the accessibility fallbacks are media queries in app.css. */
export function useDialogGlassMode(): GlassMode {
    return glassModeFor('frosted');
}

/**
 * Modal dialog on the native <dialog> + showModal(): the browser makes the rest of the page
 * inert (focus stays inside), closes on Escape and supplies the dialog role and modality, so no
 * role/aria-modal is added here. Adds initial focus, focus restore and backdrop click.
 * Glass chrome (header/backdrop), solid body for the content.
 */
export function Dialog({
    size = 'md',
    closeOnBackdrop = true,
    closeLabel = 'Fechar',
    busy = false,
    className,
    ...props
}: DialogProps) {
    const { open, description } = props;
    const onClose = useLockedClose(props.onClose, busy);
    const ref = useRef<HTMLDialogElement>(null);
    const id = useId();
    const ids = { titleId: `${id}-title`, descriptionId: description ? `${id}-description` : undefined };
    const mode = useDialogGlassMode();
    useModal(ref, open);
    useCloseEvents(ref, onClose, open);
    const onBackdrop = (event: MouseEvent<HTMLDialogElement>) => {
        if (closeOnBackdrop && event.target === event.currentTarget) onClose();
    };
    return (
        <dialog
            ref={ref}
            aria-labelledby={ids.titleId}
            aria-describedby={ids.descriptionId}
            onClick={onBackdrop}
            data-glass="frosted"
            data-glass-mode={mode}
            className={cn(DIALOG_CLASS, SIZES[size], className)}
        >
            {open && (
                <ModalContent>
                    <DialogContent {...props} onClose={onClose} ids={ids} closeLabel={closeLabel} />
                </ModalContent>
            )}
        </dialog>
    );
}

const DIALOG_CLASS =
    'ax-glass ax-dialog m-auto w-[calc(100%-2rem)] rounded-panel p-0 text-foreground backdrop:bg-black/40';
