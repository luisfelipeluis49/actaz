import { Form, Link } from '@inertiajs/react';
import type { KeyboardEvent, ReactNode } from 'react';

import { cn } from '../../components/ui';
import { portalStrings } from '../../i18n/portal';

type PortalNavProps = {
    id: string;
    open: boolean;
    onEscape: () => void;
    authenticated?: boolean;
    contactName?: string;
};

const LINK = 'ax-focus-ring block rounded-control px-2.5 py-1.5 font-medium text-foreground hover:bg-surface-subtle';

function NavLink({ href, children }: { href: string; children: ReactNode }) {
    return (
        <li>
            <Link href={href} className={LINK}>
                {children}
            </Link>
        </li>
    );
}

function LogoutForms() {
    return (
        <>
            <li>
                <Form action="/portal/sair" method="post">
                    <button
                        type="submit"
                        className={cn(LINK, 'w-full border border-border-strong bg-surface text-left')}
                    >
                        {portalStrings.nav.logout}
                    </button>
                </Form>
            </li>
            <li>
                <Form action="/portal/sair-de-todos" method="post">
                    <button
                        type="submit"
                        className="ax-focus-ring block w-full rounded-control px-2.5 py-1.5 text-left font-medium text-danger hover:bg-danger-subtle"
                    >
                        {portalStrings.nav.logoutEverywhere}
                    </button>
                </Form>
            </li>
        </>
    );
}

/** Portal links: a row from `md` up, a collapsible list below it (toggled by the Menu button). */
export function PortalNav({ id, open, onEscape, authenticated, contactName }: PortalNavProps) {
    const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
        if (event.key === 'Escape' && open) onEscape();
    };
    return (
        <nav
            id={id}
            aria-label="Navegação do portal"
            onKeyDown={onKeyDown}
            className={cn('w-full text-sm md:block md:w-auto', open ? 'block' : 'hidden')}
        >
            <ul className="flex flex-col gap-1 md:flex-row md:flex-wrap md:items-center md:gap-3">
                {authenticated && contactName && <li className="px-2.5 py-1.5 text-foreground-muted">{contactName}</li>}
                {authenticated && <NavLink href="/portal">{portalStrings.nav.cases}</NavLink>}
                {authenticated && <NavLink href="/portal/faturas">{portalStrings.nav.invoices}</NavLink>}
                {authenticated && <NavLink href="/portal/meus-dados">Meus dados</NavLink>}
                <NavLink href="/portal/privacidade">{portalStrings.nav.privacy}</NavLink>
                {authenticated && <LogoutForms />}
            </ul>
        </nav>
    );
}
