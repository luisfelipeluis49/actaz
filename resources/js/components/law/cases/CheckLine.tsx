import { type ReactNode, useId } from 'react';

import { cn } from '@/components/ui';

/** Native checkbox in the colours of the tokens. */
export const checkboxClass = 'ax-focus-ring size-4 shrink-0 rounded border-border-strong accent-primary';

interface Props {
    checked: boolean;
    onChange: (checked: boolean) => void;
    name?: string;
    hint?: ReactNode;
    /** The form was refused because this is not ticked. */
    invalid?: boolean;
    className?: string;
    children: ReactNode;
}

/** A choice to tick, with what it means under it. */
export default function CheckLine({ checked, onChange, name, hint, invalid, className, children }: Props) {
    const id = useId();
    const hintId = hint ? `${id}-hint` : undefined;
    return (
        <div className={cn('flex items-start gap-2.5 text-sm text-foreground', className)}>
            <input
                id={id}
                name={name}
                type="checkbox"
                className={cn(checkboxClass, 'mt-0.5')}
                aria-invalid={invalid || undefined}
                aria-describedby={hintId}
                checked={checked}
                onChange={(event) => onChange(event.target.checked)}
            />
            <div className="min-w-0">
                <label htmlFor={id}>{children}</label>
                {hint && (
                    <p id={hintId} className="mt-0.5 text-[0.8125rem] text-foreground-muted">
                        {hint}
                    </p>
                )}
            </div>
        </div>
    );
}
