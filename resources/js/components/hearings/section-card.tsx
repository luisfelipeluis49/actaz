import type { ReactNode } from 'react';

import { Button, Card } from '@/components/ui';

interface Props {
    headingId: string;
    title: string;
    /** "Nova audiência" / "Nova perícia"; hidden without the manage permission. */
    newLabel?: string;
    onNew?: () => void;
    empty: string;
    isEmpty: boolean;
    children: ReactNode;
    dialogs?: ReactNode;
}

/** Solid card for a dossier list section (hearings, examinations): heading, "new" action, list or empty text. */
export default function SectionCard({ headingId, title, newLabel, onNew, empty, isEmpty, children, dialogs }: Props) {
    return (
        <Card as="section" aria-labelledby={headingId} className="p-6">
            <div className="mb-4 flex flex-wrap items-center justify-between gap-2">
                <h2 id={headingId} className="font-serif text-xl text-foreground">
                    {title}
                </h2>
                {newLabel && onNew && <Button onClick={onNew}>{newLabel}</Button>}
            </div>
            {isEmpty ? (
                <p className="text-sm text-foreground-muted">{empty}</p>
            ) : (
                <ul className="divide-y divide-border">{children}</ul>
            )}
            {dialogs}
        </Card>
    );
}
