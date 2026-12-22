import type { ReactNode } from 'react';

export type PageHeaderProps = {
    title: string;
    /** One quiet line above the title: the day, on Início. */
    lead?: ReactNode;
    /** One quiet line under the title: what the screen is for, or its totals. */
    description?: ReactNode;
    /** Buttons on the title's right: at most one primary, secondary ones before it. */
    actions?: ReactNode;
};

/** The only page heading of an ERP screen (rendered by ErpLayout, so no page prints its own `h1`). */
export function PageHeader({ title, lead, description, actions }: PageHeaderProps) {
    return (
        <header data-shell="page-header" className="mb-6 flex flex-wrap items-end justify-between gap-x-8 gap-y-4">
            <div className="max-w-3xl min-w-0">
                {lead && <div className="mb-2 text-sm text-foreground-muted">{lead}</div>}
                <h1 className="font-serif text-[1.75rem] leading-[1.1] break-words text-foreground sm:text-4xl">
                    {title}
                </h1>
                {description && <div className="mt-2 text-sm leading-relaxed text-foreground-muted">{description}</div>}
            </div>
            {actions && <div className="flex flex-wrap items-center gap-2 print:hidden">{actions}</div>}
        </header>
    );
}
