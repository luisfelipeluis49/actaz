import { type ComponentPropsWithoutRef, type ElementType, type ReactNode, useRef } from 'react';

import { useLively } from './rows';

type LivelyProps<T extends ElementType> = { as?: T; children: ReactNode } & Omit<
    ComponentPropsWithoutRef<T>,
    'children'
>;

/** A list whose rows arrive, leave and change places in front of the user. Rows need stable keys. */
export function Lively<T extends ElementType = 'ul'>({ as, children, ...rest }: LivelyProps<T>) {
    const Tag = (as ?? 'ul') as ElementType;
    const ref = useRef<HTMLElement>(null);
    useLively(ref);
    return (
        <Tag ref={ref} {...rest}>
            {children}
        </Tag>
    );
}
