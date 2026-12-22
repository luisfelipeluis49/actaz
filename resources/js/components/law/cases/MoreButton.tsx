import { Button, cn } from '@/components/ui';

import { ChevronDownIcon } from './icons';

/** The quiet button at the end of a list that lets the rest of it in, and puts it away again. */
export default function MoreButton({
    open,
    onToggle,
    controls,
    children,
}: {
    open: boolean;
    onToggle: () => void;
    /** Id of what it shows, while it is shown. */
    controls?: string;
    children: string;
}) {
    return (
        <Button
            variant="ghost"
            size="sm"
            aria-expanded={open}
            aria-controls={open ? controls : undefined}
            onClick={onToggle}
            className="-ml-3.5 text-foreground-muted"
            leadingIcon={
                <ChevronDownIcon
                    className={cn('size-4 transition-transform duration-300 ease-standard', open && 'rotate-180')}
                />
            }
        >
            {children}
        </Button>
    );
}
