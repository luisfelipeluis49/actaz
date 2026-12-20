import { Head, usePage } from '@inertiajs/react';
import { createContext, type ReactNode, useContext, useId, useState } from 'react';

import { ThemeProvider, ToastProvider } from '../../components/ui';
import { ErpCommandMenu } from './ErpCommandMenu';
import { MobileDrawer } from './MobileDrawer';
import { DesktopSidebar } from './Sidebar';
import { MAIN_CONTENT_ID, SkipLink } from './SkipLink';
import { TopBar } from './TopBar';
import { useDrawer, useShellProps } from './useShell';

/** True inside the persistent shell: ErpLayout then renders only the page body. */
const InShell = createContext(false);

export function useInShell(): boolean {
    return useContext(InShell);
}

type FirmProps = { firm?: { name?: string | null } | null };

/** The firm name the page was rendered for, when its props carry the firm (most ERP pages do). */
function usePageFirmName(fallback?: string): string {
    const { props } = usePage<FirmProps>();
    return fallback ?? props.firm?.name ?? 'ActaZ';
}

/**
 * The page swaps inside <main>; keyed by component, so a new screen enters with the page
 * transition while a same-page visit (filters, pagination) keeps its state.
 */
function Main({ children }: { children: ReactNode }) {
    const { component } = usePage();
    return (
        <main id={MAIN_CONTENT_ID} tabIndex={-1} className="min-w-0 flex-1 outline-none">
            <div key={component} className="ax-page-enter">
                {children}
            </div>
        </main>
    );
}

function Chrome({ firmName, children }: { firmName: string; children: ReactNode }) {
    const { url, sections, user, notifications, unreadCount } = useShellProps();
    const drawerId = useId();
    const [drawerOpen, setDrawerOpen] = useDrawer(url);
    const [searchOpen, setSearchOpen] = useState(false);
    const counts = { '/erp/notificacoes': unreadCount };
    return (
        <>
            <SkipLink />
            <div data-shell="backdrop" className="flex min-h-dvh min-w-0">
                <DesktopSidebar {...{ firmName, sections, user, counts }} currentUrl={url} />
                <div className="flex min-w-0 flex-1 flex-col">
                    <TopBar
                        drawerId={drawerId}
                        drawerOpen={drawerOpen}
                        onOpenDrawer={() => setDrawerOpen(true)}
                        onOpenSearch={() => setSearchOpen(true)}
                        notifications={notifications}
                        unreadCount={unreadCount}
                    />
                    <Main>{children}</Main>
                </div>
            </div>
            <MobileDrawer
                {...{ id: drawerId, firmName, sections, user, counts }}
                open={drawerOpen}
                onClose={() => setDrawerOpen(false)}
                currentUrl={url}
            />
            <ErpCommandMenu sections={sections} open={searchOpen} onOpenChange={setSearchOpen} />
        </>
    );
}

/**
 * The ERP app shell (#208, #379). Registered as Inertia's default layout for ERP pages
 * (resources/js/app.tsx), so the sidebar, top bar and glass engine stay mounted across visits and
 * only the page content changes. ErpLayout falls back to it when rendered on its own.
 */
export default function ErpShell({ children, firmName }: { children: ReactNode; firmName?: string }) {
    const name = usePageFirmName(firmName);
    return (
        <div data-ui-app className="min-h-dvh min-w-0 overflow-x-clip bg-background text-foreground">
            <Head>
                <meta name="robots" content="noindex, nofollow" />
            </Head>
            <ThemeProvider>
                <ToastProvider>
                    <InShell.Provider value={true}>
                        <Chrome firmName={name}>{children}</Chrome>
                    </InShell.Provider>
                </ToastProvider>
            </ThemeProvider>
        </div>
    );
}

/** Pages rendered without the shell: printable documents and the public client views. */
const STANDALONE = new Set(['Erp/Finance/InvoiceClient', 'Erp/Crm/Proposals/Print', 'Erp/Finance/ClientFundPrint']);

/** Inertia default-layout resolver: the persistent shell for every ERP page except printables. */
export function erpLayoutFor(name: string) {
    return name.startsWith('Erp/') && !STANDALONE.has(name) ? ErpShell : undefined;
}
