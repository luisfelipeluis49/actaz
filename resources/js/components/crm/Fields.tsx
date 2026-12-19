import type { ReactNode } from 'react';
import { buttonClasses } from '../ui';

export const crmField =
    'ax-focus-ring w-full rounded-control border border-border-strong bg-surface px-3 py-2 text-sm text-foreground placeholder:text-foreground-muted disabled:cursor-not-allowed disabled:bg-surface-subtle aria-invalid:border-danger';
export const crmButton = buttonClasses('primary', 'md', 'aria-disabled:opacity-55');

export function CrmField({
    id,
    label,
    error,
    children,
}: {
    id: string;
    label: string;
    error?: string;
    children: ReactNode;
}) {
    return (
        <div className="min-w-0 space-y-1">
            <label htmlFor={id} className="block text-sm font-medium text-foreground">
                {label}
            </label>
            {children}
            {error && (
                <p id={`${id}-error`} role="alert" className="text-sm font-medium text-danger">
                    {error}
                </p>
            )}
        </div>
    );
}
