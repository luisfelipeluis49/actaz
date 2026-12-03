import { useEffect, useRef, type ReactNode } from 'react';

import { agendaStrings as t } from './strings';

export const controlClass =
    'w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600 aria-invalid:border-red-600';

export const buttonClass = {
    primary:
        'inline-flex items-center justify-center rounded-md bg-indigo-600 px-3 py-2 text-sm font-medium text-white hover:bg-indigo-500 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600 disabled:opacity-60',
    secondary:
        'inline-flex items-center justify-center rounded-md border border-slate-300 bg-white px-3 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-600',
    danger: 'inline-flex items-center justify-center rounded-md border border-red-200 bg-white px-3 py-2 text-sm font-medium text-red-700 hover:bg-red-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-red-600',
    small: 'inline-flex items-center rounded border border-slate-300 bg-white px-2 py-1 text-xs font-medium text-slate-700 hover:bg-slate-100 focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-indigo-600',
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
            <label htmlFor={id} className="text-sm font-medium text-slate-700">
                {label}
            </label>
            {children}
            {hint && (
                <p id={`${id}-hint`} className="text-xs text-slate-500">
                    {hint}
                </p>
            )}
            {error && (
                <p id={`${id}-error`} className="text-xs text-red-700">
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
            className="m-auto w-full max-w-xl rounded-xl border border-slate-200 bg-white p-0 shadow-xl overscroll-contain backdrop:bg-slate-900/40"
        >
            {open && (
                <div className="flex flex-col gap-4 p-6">
                    <div className="flex items-start justify-between gap-4">
                        <h1 id={titleId} className="text-lg font-semibold text-slate-900">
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
