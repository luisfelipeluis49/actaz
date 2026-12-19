import type { ReactNode } from 'react';

import { Card, cn, ThemeProvider, ThemeToggle } from '../ui';

/**
 * Design-system root for pages outside ErpLayout/PortalLayout (sign-in, 2FA, invites, errors):
 * tokens, dark mode and a small theme switch in the corner.
 */
export function StandaloneShell({ children, className }: { children: ReactNode; className?: string }) {
    return (
        <div data-ui-app className={cn('min-h-dvh bg-background text-foreground', className)}>
            <ThemeProvider>
                <header className="fixed top-3 right-3 z-10">
                    <ThemeToggle showLabels={false} />
                </header>
                {children}
            </ThemeProvider>
        </div>
    );
}

interface AuthCardProps {
    title: ReactNode;
    subtitle?: ReactNode;
    children: ReactNode;
}

/** Centred, solid sign-in card (forms are never glass) inside the standalone shell. */
export function AuthCard({ title, subtitle, children }: AuthCardProps) {
    return (
        <StandaloneShell>
            <main className="mx-auto flex min-h-dvh max-w-md flex-col justify-center px-4 py-12 sm:px-6">
                <Card className="p-6 sm:p-8">
                    <h1 className="font-serif text-3xl leading-tight text-foreground">{title}</h1>
                    {subtitle && <p className="mt-2 text-sm text-foreground-muted">{subtitle}</p>}
                    {children}
                </Card>
            </main>
        </StandaloneShell>
    );
}

/** Form-level error (not tied to one field). */
export function FormAlert({ children }: { children: ReactNode }) {
    return (
        <p role="alert" className="text-sm font-medium text-danger">
            {children}
        </p>
    );
}
