import { Head, usePage } from '@inertiajs/react';
import { createContext, type ReactNode, useContext, useId, useLayoutEffect, useRef, useState } from 'react';

import { AssistantDock, AssistantProvider } from '../../components/assistant';
import { enterScreen, soften } from '../../components/motion';
import { ConfirmProvider, ThemeProvider, ToastProvider } from '../../components/ui';
import { ErpCommandMenu } from './ErpCommandMenu';
import { registerShell } from './layoutFor';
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

type FirmProps = { firm?: { name?: string | null } | null; firm_name?: string | null };

/** The firm name the page was rendered for, when its props carry the firm (most ERP pages do). */
function usePageFirmName(fallback?: string): string {
    const { props } = usePage<FirmProps>();
    return fallback ?? props.firm?.name ?? props.firm_name ?? 'ActaZ';
}

/** One screen: it builds itself as it arrives, title first, and stays soft while its data changes. */
function Screen({ component, children }: { component: string; children: ReactNode }) {
    const ref = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        const screen = ref.current;
        if (!screen) return undefined;
        enterScreen(screen, component);
        return soften(screen);
    }, [component]);
    return <div ref={ref}>{children}</div>;
}

/**
 * The page swaps inside <main>; keyed by component, so another screen arrives anew while a
 * same-page visit (filters, pagination) keeps its state.
 */
function Main({ children }: { children: ReactNode }) {
    const { component } = usePage();
    return (
        <main id={MAIN_CONTENT_ID} tabIndex={-1} className="min-w-0 flex-1 outline-none">
            <Screen key={component} component={component}>
                {children}
            </Screen>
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
        <AssistantProvider sections={sections}>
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
                    <div className="flex min-w-0 flex-1">
                        <Main>{children}</Main>
                        <AssistantDock />
                    </div>
                </div>
            </div>
            <MobileDrawer
                {...{ id: drawerId, firmName, sections, user, counts }}
                open={drawerOpen}
                onClose={() => setDrawerOpen(false)}
                currentUrl={url}
            />
            <ErpCommandMenu sections={sections} open={searchOpen} onOpenChange={setSearchOpen} />
        </AssistantProvider>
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
                    <ConfirmProvider>
                        <InShell.Provider value={true}>
                            <Chrome firmName={name}>{children}</Chrome>
                        </InShell.Provider>
                    </ConfirmProvider>
                </ToastProvider>
            </ThemeProvider>
        </div>
    );
}

registerShell(ErpShell);
