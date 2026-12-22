import type { ReactNode } from 'react';

import { Swap } from '../motion';
import { cn } from '../ui/cn';

type Props = {
    /** What the words stand for: a clock inside them may tick without the line changing. */
    about: string;
    /** Work in progress: a soft light passes over the words. */
    working?: boolean;
    className?: string;
    children: ReactNode;
};

/** One line of text that turns into another in place, cut with an ellipsis when it is long. */
export function Words({ about, working = false, className, children }: Props) {
    return (
        <Swap value={about} className={cn('min-w-0', className)}>
            <span className={cn('ax-line', working && 'ax-working-words')}>{children}</span>
        </Swap>
    );
}
