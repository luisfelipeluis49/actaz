import type { ReactNode } from 'react';

import { cn } from '../components/ui';
import ErpShell, { useInShell } from './erp/ErpShell';
import { PageHeader, type PageHeaderProps } from './erp/PageHeader';
import { ShellNotices } from './erp/ShellNotices';
import { useShellProps } from './erp/useShell';

type ErpLayoutProps = PageHeaderProps & {
    firmName?: string;
    children: ReactNode;
    /** Denser vertical rhythm. The gutter is the same on every page, so titles never jump. */
    compact?: boolean;
};

/** Solid content area on one gutter and one maximum width: title row, shell notices, the page. */
function PageBody({ compact = false, children, ...header }: Omit<ErpLayoutProps, 'firmName'>) {
    const { url, siteIdentity, supervisorName } = useShellProps();
    return (
        <div
            className={cn(
                'mx-auto w-full max-w-[1680px] min-w-0 px-4 pb-12 sm:px-6 lg:px-8',
                compact ? 'pt-5' : 'pt-7',
            )}
        >
            <PageHeader {...header} />
            <ShellNotices siteIdentity={siteIdentity} supervisorName={supervisorName} currentUrl={url} />
            {children}
        </div>
    );
}

/**
 * Contract kept for every ERP page (#208). Inside the persistent shell (#379) it renders only the
 * page body, so navigating never remounts the chrome; on its own (tests, a page without the
 * default layout) it brings the whole shell with it.
 */
export default function ErpLayout({ firmName, children, ...page }: ErpLayoutProps) {
    const body = <PageBody {...page}>{children}</PageBody>;
    return useInShell() ? body : <ErpShell firmName={firmName}>{body}</ErpShell>;
}
