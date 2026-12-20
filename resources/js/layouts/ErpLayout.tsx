import type { ReactNode } from 'react';

import { cn } from '../components/ui';
import ErpShell, { useInShell } from './erp/ErpShell';
import { ShellNotices } from './erp/ShellNotices';
import { useShellProps } from './erp/useShell';

interface ErpLayoutProps {
    firmName?: string;
    title: string;
    children: ReactNode;
    /** Tighter page padding. The mobile drawer serves every page, compact or not. */
    compact?: boolean;
}

/** Solid content area: page title, shell notices and the page itself. Never glass. */
function PageBody({ title, compact = false, children }: Omit<ErpLayoutProps, 'firmName'>) {
    const { url, siteIdentity, supervisorName } = useShellProps();
    return (
        <div className={cn('min-w-0 overflow-x-auto', compact ? 'p-4 md:p-6' : 'p-4 sm:p-6 lg:p-8')}>
            <h1 className="mb-4 font-serif text-2xl leading-tight break-words text-foreground sm:text-3xl">{title}</h1>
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
export default function ErpLayout({ firmName, title, children, compact = false }: ErpLayoutProps) {
    const body = (
        <PageBody title={title} compact={compact}>
            {children}
        </PageBody>
    );
    return useInShell() ? body : <ErpShell firmName={firmName}>{body}</ErpShell>;
}
