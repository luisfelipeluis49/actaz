import type { InputHTMLAttributes } from 'react';

import { cn, useFieldAria } from '../../ui';

export const fileInputClass =
    'ax-focus-ring block w-full rounded-control text-sm text-foreground file:mr-3 file:rounded-control file:border file:border-border-strong file:bg-surface-subtle file:px-3 file:py-1.5 file:text-sm file:font-medium file:text-foreground';

/** Native file picker styled with tokens; inside <FormField> it picks up the label, hint and error wiring. */
export function FileInput({ className, ...props }: Omit<InputHTMLAttributes<HTMLInputElement>, 'type'>) {
    const aria = useFieldAria(props);
    return <input {...aria} type="file" className={cn(fileInputClass, className)} />;
}
