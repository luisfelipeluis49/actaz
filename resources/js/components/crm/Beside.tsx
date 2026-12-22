import { type ReactNode, type RefObject, useLayoutEffect, useRef } from 'react';

import { closeRoom, makeRoom } from '../motion';
import { cn } from '../ui';

type BesideProps = {
    /** Whether what it stands beside was there before, so that this one is news. */
    settled: RefObject<boolean>;
    className?: string;
    children: ReactNode;
};

/** A control that comes and goes on a line: its room opens and closes sideways and the others follow. */
export function Beside({ settled, className, children }: BesideProps) {
    const ref = useRef<HTMLSpanElement>(null);
    useLayoutEffect(() => {
        const element = ref.current;
        if (!element) return undefined;
        if (settled.current) makeRoom(element, 'inline');
        return () => closeRoom(element, 'inline');
    }, [settled]);
    return (
        <span ref={ref} className={cn('inline-flex shrink-0', className)}>
            {children}
        </span>
    );
}
