import { Head } from '@inertiajs/react';
import { type ReactNode, useId, useState } from 'react';

import { cn, ThemeProvider, ToastProvider } from '../components/ui';
import { ErpCommandMenu } from './erp/ErpCommandMenu';
import { MobileDrawer } from './erp/MobileDrawer';
import { ShellNotices } from './erp/ShellNotices';
import { DesktopSidebar } from './erp/Sidebar';
import { MAIN_CONTENT_ID, SkipLink } from './erp/SkipLink';
import { TopBar } from './erp/TopBar';
import { useDrawer, useShellProps } from './erp/useShell';

interface ErpLayoutProps {
    firmName?: string;
    title: string;
    children: ReactNode;
    /** Tighter page padding. The mobile drawer serves every page, compact or not. */
    compact?: boolean;
}

type ShellProps = Required<Omit<ErpLayoutProps, 'children'>> & { children: ReactNode };

/** Solid content surface: page title, shell notices and the page itself. Never glass. */
function MainContent({ title, compact, children }: Omit<ShellProps, 'firmName'>) {
    const { url, siteIdentity, supervisorName } = useShellProps();
    return (
        <main
            id={MAIN_CONTENT_ID}
            tabIndex={-1}
            className={cn(
                'min-w-0 flex-1 overflow-x-auto bg-background outline-none',
                compact ? 'p-4 md:p-6' : 'p-4 sm:p-6 lg:p-8',
            )}
        >
            <h1 className="mb-4 font-serif text-2xl leading-tight break-words text-foreground sm:text-3xl">{title}</h1>
            <ShellNotices siteIdentity={siteIdentity} supervisorName={supervisorName} currentUrl={url} />
            {children}
        </main>
    );
}

/** Lives inside the providers, so it (and the command menu) can use the theme. */
function ErpShell({ firmName, title, compact, children }: ShellProps) {
    const { url, sections, user, notifications, unreadCount } = useShellProps();
    const drawerId = useId();
    const [drawerOpen, setDrawerOpen] = useDrawer(url);
    const [searchOpen, setSearchOpen] = useState(false);
    return (
        <>
            <SkipLink />
            <div className="flex min-h-dvh min-w-0">
                <DesktopSidebar firmName={firmName} sections={sections} currentUrl={url} user={user} />
                <div className="flex min-w-0 flex-1 flex-col">
                    <TopBar
                        firmName={firmName}
                        drawerId={drawerId}
                        drawerOpen={drawerOpen}
                        onOpenDrawer={() => setDrawerOpen(true)}
                        onOpenSearch={() => setSearchOpen(true)}
                        notifications={notifications}
                        unreadCount={unreadCount}
                    />
                    <MainContent title={title} compact={compact}>
                        {children}
                    </MainContent>
                </div>
            </div>
            <MobileDrawer
                {...{ id: drawerId, firmName, sections, user }}
                open={drawerOpen}
                onClose={() => setDrawerOpen(false)}
                currentUrl={url}
            />
            <ErpCommandMenu sections={sections} open={searchOpen} onOpenChange={setSearchOpen} />
        </>
    );
}

/**
 * ERP app shell (#208): glass chrome (sidebar, top bar, drawer, command menu) around a solid
 * content area, with dark mode and toasts. Contract kept for every ERP page.
 */
export default function ErpLayout({ firmName = 'ActaZ', title, children, compact = false }: ErpLayoutProps) {
    return (
        <div data-ui-app className="min-h-dvh min-w-0 overflow-x-clip bg-background text-foreground">
            <Head>
                <meta name="robots" content="noindex, nofollow" />
            </Head>
            <ThemeProvider>
                <ToastProvider>
                    <ErpShell firmName={firmName} title={title} compact={compact}>
                        {children}
                    </ErpShell>
                </ToastProvider>
            </ThemeProvider>
        </div>
    );
}
