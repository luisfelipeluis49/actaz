import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { Card } from '../ui';

interface Props {
    title: ReactNode;
    subtitle: ReactNode;
    footerHref: string;
    footerLabel: ReactNode;
    children: ReactNode;
}

/** Portal sign-in card: solid (it holds a form), with a link to the other sign-in step below. */
export function PortalAuthCard({ title, subtitle, footerHref, footerLabel, children }: Props) {
    return (
        <Card className="mx-auto max-w-md p-6">
            <h1 className="font-serif text-3xl leading-tight text-foreground">{title}</h1>
            <p className="mt-2 text-sm text-foreground-muted">{subtitle}</p>
            {children}
            <div className="mt-6 border-t border-border pt-4 text-center text-sm">
                <Link
                    href={footerHref}
                    className="ax-focus-ring rounded-control font-medium text-foreground underline underline-offset-2 hover:no-underline"
                >
                    {footerLabel}
                </Link>
            </div>
        </Card>
    );
}
