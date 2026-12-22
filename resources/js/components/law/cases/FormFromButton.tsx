import { type ReactNode, useState } from 'react';

import { Unfold } from '@/components/motion';
import { Button, type ButtonVariant, cn } from '@/components/ui';

/**
 * A line that says how things stand, with the button that changes it at its end. The button turns
 * into the form, which takes the room under the line, and the form turns back into the button.
 */
export default function FormFromButton({
    button,
    label,
    variant = 'secondary',
    className,
    children,
    form,
}: {
    /** Verb and object: "Registrar desfecho". */
    button: string;
    /** Names the form for assistive technology; the button's words by default. */
    label?: string;
    variant?: ButtonVariant;
    className?: string;
    /** How things stand now. */
    children?: ReactNode;
    form: (close: () => void) => ReactNode;
}) {
    const [open, setOpen] = useState(false);
    return (
        <div className={cn('flex flex-wrap items-center justify-between gap-x-6 gap-y-4', className)}>
            {children && <div className="min-w-0 flex-1 basis-64 text-sm text-foreground-muted">{children}</div>}
            <div className={cn(open && 'min-w-0 basis-full')}>
                <Unfold
                    label={label ?? button}
                    open={open}
                    onOpenChange={setOpen}
                    className="rounded-card border border-border bg-surface shadow-elev-1"
                    trigger={(props) => (
                        <Button {...props} variant={variant} size="sm">
                            {button}
                        </Button>
                    )}
                >
                    {form}
                </Unfold>
            </div>
        </div>
    );
}

/** The end of a form that came out of a button: the way back, then what saves it. */
export function FormEnd({
    onCancel,
    start,
    children,
}: {
    onCancel: () => void;
    /** Another way out of the form, on the far side of what saves it. */
    start?: ReactNode;
    children: ReactNode;
}) {
    return (
        <div className="flex flex-wrap items-center justify-end gap-2">
            {start && <div className="mr-auto">{start}</div>}
            <Button variant="ghost" size="sm" onClick={onCancel}>
                Cancelar
            </Button>
            {children}
        </div>
    );
}
