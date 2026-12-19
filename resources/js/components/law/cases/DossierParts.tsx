import type { ReactNode } from 'react';

import { Card } from '@/components/ui';

/** A titled, solid dossier card section. */
export function Section({ title, id, children }: { title: string; id: string; children: ReactNode }) {
    return (
        <Card as="section" aria-labelledby={id} className="p-6">
            <h2 id={id} className="mb-4 font-serif text-xl text-foreground">
                {title}
            </h2>
            {children}
        </Card>
    );
}

export function Detail({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div>
            <dt className="text-xs font-medium tracking-wider text-foreground-muted uppercase">{label}</dt>
            <dd className="mt-1 text-sm text-foreground">{children}</dd>
        </div>
    );
}
