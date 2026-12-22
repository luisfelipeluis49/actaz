import type { ReactNode } from 'react';
import { buttonClasses, cn } from '../ui';
import { controlBase } from '../ui/Input';

export const crmField = cn(controlBase, 'min-h-10 py-2 disabled:bg-surface-subtle');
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
