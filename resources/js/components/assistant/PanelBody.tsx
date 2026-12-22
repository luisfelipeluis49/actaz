import { Link } from '@inertiajs/react';

import { assistantText as text, assistenteText } from '../../i18n/assistente';
import { NavIcon } from '../../layouts/erp/NavIcons';
import { buttonClasses } from '../ui';
import { AskComposer } from './AskComposer';
import { useAssistantState } from './context';
import { RunList } from './RunList';
import { TroubleLine } from './TroubleLine';

const CONFIGURE_HREF = '/erp/site/publicacao';

/** The firm has the AI switched off: what that means and where to change it. */
export function NotConfigured({ as: Heading = 'h3', className }: { as?: 'h2' | 'h3'; className?: string }) {
    return (
        <div className={className} data-assistant="off">
            <Heading className="text-sm font-medium text-foreground">{assistenteText.notConfiguredTitle}</Heading>
            <p className="mt-1.5 max-w-[46rem] text-[0.8125rem] leading-5 text-pretty text-foreground-muted">
                {assistenteText.notConfiguredBody}
            </p>
            <Link href={CONFIGURE_HREF} className={buttonClasses('secondary', 'sm', 'mt-4')}>
                {assistenteText.configureLink}
            </Link>
        </div>
    );
}

/** Nothing asked yet: what it is for, in one sentence. The suggestions are right below, by the field. */
function Empty() {
    return (
        <div className="grid h-full place-items-center px-8 text-center" data-assistant="empty">
            <div className="max-w-72">
                <span className="mx-auto grid size-11 place-items-center rounded-2xl bg-highlight text-highlight-foreground">
                    <NavIcon name="sparkles" className="size-5" />
                </span>
                <h3 className="mt-4 text-base font-semibold text-foreground">{text.panel.emptyTitle}</h3>
                <p className="mt-1.5 text-[0.8125rem] leading-5 text-foreground-muted">{text.panel.empty}</p>
            </div>
        </div>
    );
}

/** The tasks, between the header and the composer. */
function Tasks() {
    const loaded = useAssistantState((state) => state.loaded);
    const trouble = useAssistantState((state) => state.trouble);
    const runs = useAssistantState((state) => state.runs);
    if (runs.length > 0) return <RunList runs={runs} place="panel" />;
    if (loaded) return <Empty />;
    if (trouble) return null;
    return <p className="ax-late px-1 text-[0.8125rem] text-foreground-muted">{text.panel.loading}</p>;
}

/** From the header down: the list, which scrolls, and the composer, always in reach. */
export function PanelBody() {
    const enabled = useAssistantState((state) => state.aiEnabled);
    if (enabled === false) return <NotConfigured className="p-4" />;
    return (
        <>
            <div data-morph-scroll className="ax-assistant-list min-h-0 flex-1 px-3 pt-1.5 pb-3">
                <Tasks />
            </div>
            <TroubleLine className="px-3" />
            {enabled && (
                <div className="shrink-0 px-3 pb-3">
                    <AskComposer />
                </div>
            )}
        </>
    );
}
