import type { ReactNode } from 'react';

type CheckRowProps = {
    id?: string;
    checked: boolean;
    disabled?: boolean;
    onChange: (checked: boolean) => void;
    children: ReactNode;
};

/** A box to tick and the words beside it, both of them the target. */
export function CheckRow({ id, checked, disabled, onChange, children }: CheckRowProps) {
    return (
        <label className="flex w-fit cursor-pointer items-start gap-2.5 text-sm text-foreground transition-opacity has-disabled:cursor-not-allowed has-disabled:opacity-60">
            <input
                id={id}
                type="checkbox"
                className="ax-focus-ring mt-0.5 size-4 shrink-0 cursor-pointer rounded-sm accent-primary disabled:cursor-not-allowed"
                checked={checked}
                disabled={disabled}
                onChange={(event) => onChange(event.target.checked)}
            />
            <span>{children}</span>
        </label>
    );
}
