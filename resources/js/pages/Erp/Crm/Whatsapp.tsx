import { Head, Link } from '@inertiajs/react';

import { textLink } from '../../../components/adm/AdmUi';
import { CrmIcon } from '../../../components/crm/icons';
import { SplitView } from '../../../components/crm/SplitView';
import {
    type MessageItem,
    type ThreadItem,
    ThreadList,
    ThreadPanel,
    type WhatsappTemplate,
} from '../../../components/crm/WhatsappThread';
import { EmptyState } from '../../../components/ui';
import { chatText as text } from '../../../i18n/crm-inbox';
import { whatsappText } from '../../../i18n/whatsapp';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    threads: ThreadItem[];
    active_thread: ThreadItem | null;
    messages: MessageItem[];
    templates?: WhatsappTemplate[];
    connected?: boolean;
    can_configure?: boolean;
}

/** An empty inbox of a firm that is not connected must not look like a quiet day. */
function EmptyInbox({ connected, canConfigure }: { connected: boolean; canConfigure: boolean }) {
    const { inbox } = whatsappText;
    const icon = <CrmIcon name="whatsapp" className="size-5" />;
    if (connected) {
        return (
            <EmptyState icon={icon} title={text.none}>
                {text.noneHint}
            </EmptyState>
        );
    }
    return (
        <EmptyState icon={icon} title={inbox.notConnected}>
            {inbox.notConnectedHint}{' '}
            {canConfigure ? (
                <Link href="/adm/whatsapp" className={textLink}>
                    {inbox.connect}
                </Link>
            ) : (
                inbox.askToConnect
            )}
        </EmptyState>
    );
}

export default function CrmWhatsapp(props: Props) {
    const { firm, threads, active_thread, messages, templates = [] } = props;
    const { connected = true, can_configure = false } = props;
    const waiting = threads.filter((thread) => thread.needs_human_attention).length;
    const summary = threads.length > 0 && <p>{text.summary(threads.length, waiting)}</p>;
    return (
        <ErpLayout firmName={firm.name} title={whatsappText.inboxTitle} description={summary}>
            <Head title={whatsappText.inboxTitle} />
            {threads.length === 0 ? (
                <EmptyInbox connected={connected} canConfigure={can_configure} />
            ) : (
                <SplitView list={<ThreadList threads={threads} activeId={active_thread?.id} />}>
                    {active_thread ? (
                        <ThreadPanel thread={active_thread} messages={messages} templates={templates} />
                    ) : (
                        <p className="m-auto p-8 text-center text-sm text-foreground-muted">
                            {whatsappText.inbox.selectThread}
                        </p>
                    )}
                </SplitView>
            )}
        </ErpLayout>
    );
}
