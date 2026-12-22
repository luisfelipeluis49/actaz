import type { ButtonHTMLAttributes, Ref } from 'react';

import { cn } from '../ui/cn';
import { Icon, type IconName } from './icons';

type Props = Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'aria-label' | 'children'> & {
    icon: IconName;
    label: string;
    /** Unavailable for now. It keeps the focus, unlike `disabled`: a step moved to the top is still in hand. */
    off?: boolean;
    ref?: Ref<HTMLButtonElement>;
};

/** A small round control that is only its icon. */
export function IconButton({ icon, label, off = false, className, onClick, ...rest }: Props) {
    return (
        <button
            {...rest}
            type="button"
            aria-label={label}
            title={label}
            aria-disabled={off || undefined}
            onClick={off ? undefined : onClick}
            className={cn(
                'ax-focus-ring grid size-8 shrink-0 cursor-pointer place-items-center rounded-full text-foreground-muted transition duration-150 ease-standard hover:bg-foreground/8 hover:text-foreground aria-disabled:cursor-default aria-disabled:opacity-35 aria-disabled:hover:bg-transparent',
                className,
            )}
        >
            <Icon name={icon} />
        </button>
    );
}
