import type { ReactNode } from 'react';

/** One matter of a section that holds several, under the line that parts it from the one before. */
export default function PanelBlock({
    title,
    end,
    children,
}: {
    title: ReactNode;
    /** What can be done about it, on the title's right. */
    end?: ReactNode;
    children: ReactNode;
}) {
    return (
        <div className="py-5 first:pt-0 last:pb-0">
            <div className="mb-2 flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
                <h3 className="flex items-center gap-2 text-sm font-semibold text-foreground">{title}</h3>
                {end}
            </div>
            {children}
        </div>
    );
}
