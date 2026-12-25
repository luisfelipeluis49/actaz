import { Head, Link, usePage } from '@inertiajs/react';
import { type ReactNode, useId, useRef, useState } from 'react';

import { GlassSurface, Notice, ThemeProvider, ThemeToggle, ToastProvider } from '../components/ui';
import { portalStrings } from '../i18n/portal';
import { ShellIcon } from './erp/icons';
import { MAIN_CONTENT_ID, SkipLink } from './erp/SkipLink';
import { PortalNav } from './portal/PortalNav';

interface Props {
    title: string;
    firmName: string;
    authenticated?: boolean;
    contactName?: string;
    children: ReactNode;
}

type HeaderProps = Pick<Props, 'firmName' | 'authenticated' | 'contactName'>;

function PortalBrand({ firmName, authenticated }: HeaderProps) {
    return (
        <div className="min-w-0">
            <p className="truncate text-xs font-semibold tracking-wide text-foreground-muted uppercase">{firmName}</p>
            <Link
                href={authenticated ? '/portal' : '/portal/entrar'}
                className="ax-focus-ring rounded-control font-serif text-xl leading-tight text-foreground"
            >
                {portalStrings.brand}
            </Link>
        </div>
    );
}

/** Below `md` the links collapse behind a Menu disclosure; Escape closes it and refocuses the button. */
function PortalHeader(props: HeaderProps) {
    const [open, setOpen] = useState(false);
    const menuId = useId();
    const buttonRef = useRef<HTMLButtonElement>(null);
    const close = () => {
        setOpen(false);
        buttonRef.current?.focus();
    };
    return (
        <GlassSurface
            as="header"
            level="frosted"
            radius={0}
            data-shell="topbar"
            className="sticky top-0 z-30 rounded-none border-x-0 border-t-0 print:hidden"
        >
            <div className="mx-auto flex max-w-4xl min-w-0 flex-wrap items-center justify-between gap-3 px-4 py-3 sm:px-6">
                <PortalBrand {...props} />
                <div className="flex shrink-0 items-center gap-2">
                    <ThemeToggle showLabels={false} />
                    <button
                        ref={buttonRef}
                        type="button"
                        onClick={() => setOpen(!open)}
                        aria-expanded={open}
                        aria-controls={menuId}
                        data-shell="menu-button"
                        className="ax-focus-ring inline-flex items-center gap-1.5 rounded-control px-2.5 py-1.5 text-sm font-medium text-foreground hover:bg-surface-subtle md:hidden"
                    >
                        <ShellIcon name="menu" />
                        Menu
                    </button>
                </div>
                <PortalNav {...props} id={menuId} open={open} onEscape={close} />
            </div>
        </GlassSurface>
    );
}

/** The answer of the server to the last action. It may be a refusal, so it has no colour of success. */
function StatusBanner() {
    const { status } = usePage<{ status?: string }>().props;
    // A page may have a `status` of its own that is not a text.
    if (typeof status !== 'string' || status === '') return null;
    return (
        <Notice role="status" className="mb-6">
            {status}
        </Notice>
    );
}

/** Client portal shell (#208): glass top bar, solid content, dark mode. Contract kept for portal pages. */
export default function PortalLayout({ title, firmName, authenticated = false, contactName, children }: Props) {
    return (
        <div data-ui-app className="min-h-dvh min-w-0 overflow-x-clip bg-background text-foreground">
            <Head title={`${title} — ${portalStrings.brand}`}>
                <meta name="robots" content="noindex, nofollow" />
            </Head>
            <ThemeProvider>
                <ToastProvider>
                    <SkipLink />
                    <PortalHeader firmName={firmName} authenticated={authenticated} contactName={contactName} />
                    <main
                        id={MAIN_CONTENT_ID}
                        tabIndex={-1}
                        className="mx-auto max-w-4xl min-w-0 bg-background px-4 py-8 outline-none sm:px-6"
                    >
                        <StatusBanner />
                        {children}
                    </main>
                </ToastProvider>
            </ThemeProvider>
        </div>
    );
}
