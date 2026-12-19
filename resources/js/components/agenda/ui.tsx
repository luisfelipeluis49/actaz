import { useEffect, useRef, type ReactNode } from 'react';

import { buttonBase, buttonClasses } from '../ui/Button';
import { cn } from '../ui/cn';
import { controlBase } from '../ui/Input';
import { agendaStrings as t } from './strings';

export const controlClass = cn(controlBase, 'py-2');

/** Outlined buttons built on the design-system base (focus ring, radius, disabled state). */
const outlined = cn(buttonBase, 'border bg-surface');

export const buttonClass = {
    primary: buttonClasses('primary', 'md'),
    secondary: buttonClasses('secondary', 'md'),
    danger: cn(outlined, 'h-10 gap-2 border-danger px-4 text-sm text-danger hover:bg-danger-subtle'),
    small: cn(outlined, 'h-7 gap-1 border-border-strong px-2 text-xs text-foreground hover:bg-surface-subtle'),
};

interface FieldProps {
    id: string;
    label: string;
    error?: string;
    hint?: string;
    children: ReactNode;
}

/** A labelled control; its input must set `aria-describedby={describedBy(id, error, hint)}`. */
export function Field({ id, label, error, hint, children }: FieldProps) {
    return (
        <div className="flex flex-col gap-1">
            <label htmlFor={id} className="text-sm font-medium text-foreground">
                {label}
            </label>
            {children}
            {hint && (
                <p id={`${id}-hint`} className="text-xs text-foreground-muted">
                    {hint}
                </p>
            )}
            {error && (
                <p id={`${id}-error`} className="text-xs font-medium text-danger">
                    {error}
                </p>
            )}
        </div>
    );
}

export function describedBy(id: string, error?: string, hint?: string): string | undefined {
    const ids = [hint ? `${id}-hint` : null, error ? `${id}-error` : null].filter(Boolean);
    return ids.length > 0 ? ids.join(' ') : undefined;
}

interface ModalProps {
    open: boolean;
    titleId: string;
    title: string;
    onClose: () => void;
    children: ReactNode;
}

/** Native modal `<dialog>`: the browser provides focus containment, `Esc` and focus return. */
export function Modal({ open, titleId, title, onClose, children }: ModalProps) {
    const ref = useRef<HTMLDialogElement>(null);

    useEffect(() => {
        const dialog = ref.current;
        if (!dialog) {
            return;
        }
        if (open && !dialog.open) {
            dialog.showModal();
            // React's autoFocus runs before showModal(), so focus the first form field explicitly...
            dialog.querySelector<HTMLElement>('form input, form select, form textarea')?.focus();
        } else if (!open && dialog.open) {
            dialog.close();
        }
    }, [open]);

    return (
        <dialog
            ref={ref}
            aria-labelledby={titleId}
            onClose={onClose}
            className="m-auto w-[calc(100%-2rem)] max-w-xl overscroll-contain rounded-panel border border-border bg-surface p-0 text-foreground shadow-elev-3 backdrop:bg-black/40"
        >
            {open && (
                <div className="flex flex-col gap-4 p-6">
                    <div className="flex items-start justify-between gap-4">
                        <h1 id={titleId} className="font-serif text-2xl leading-tight text-foreground">
                            {title}
                        </h1>
                        <button type="button" className={buttonClass.small} onClick={() => ref.current?.close()}>
                            {t.actions.close}
                        </button>
                    </div>
                    {children}
                </div>
            )}
        </dialog>
    );
}
