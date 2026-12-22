import { type ReactNode, useId, useState } from 'react';

import { Reveal } from '@/components/motion';

import MoreButton from './MoreButton';

/** The first rows of a long list; the button at its end lets the rest in. */
export default function LongList<T>({
    items,
    limit = 5,
    as: List = 'ul',
    label,
    className,
    children,
}: {
    items: T[];
    limit?: number;
    as?: 'ul' | 'ol';
    label?: string;
    className?: string;
    children: (item: T) => ReactNode;
}) {
    const [open, setOpen] = useState(false);
    const id = useId();
    const rest = items.slice(limit);
    return (
        <>
            <List aria-label={label} className={className}>
                {items.slice(0, limit).map(children)}
            </List>
            {open && (
                <Reveal id={id}>
                    <List className={className}>{rest.map(children)}</List>
                </Reveal>
            )}
            {rest.length > 0 && (
                <div className="mt-3 -mb-1.5">
                    <MoreButton open={open} onToggle={() => setOpen(!open)} controls={id}>
                        {open ? 'Mostrar menos' : `Mostrar mais ${rest.length}`}
                    </MoreButton>
                </div>
            )}
        </>
    );
}
