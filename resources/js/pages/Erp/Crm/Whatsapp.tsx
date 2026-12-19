import {
    type MessageItem,
    type ThreadItem,
    ThreadList,
    ThreadPanel,
    type WhatsappTemplate,
} from '../../../components/crm/WhatsappThread';
import { whatsappText } from '../../../i18n/whatsapp';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    threads: ThreadItem[];
    active_thread: ThreadItem | null;
    messages: MessageItem[];
    templates?: WhatsappTemplate[];
}

export default function CrmWhatsapp({ firm, threads, active_thread, messages, templates = [] }: Props) {
    return (
        <ErpLayout firmName={firm.name} title={whatsappText.inboxTitle}>
            <div className="space-y-4">
                <p className="text-sm text-foreground-muted">{whatsappText.inboxSubtitle}</p>
                {threads.length === 0 ? (
                    <div className="rounded-card border border-border bg-surface p-8 text-center text-sm text-foreground-muted">
                        {whatsappText.inbox.noThreads}
                    </div>
                ) : (
                    <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
                        <ThreadList threads={threads} activeId={active_thread?.id} />
                        <section className="flex flex-col rounded-card border border-border bg-surface text-foreground shadow-elev-1 lg:col-span-2">
                            {active_thread ? (
                                <ThreadPanel thread={active_thread} messages={messages} templates={templates} />
                            ) : (
                                <div className="p-8 text-center text-sm text-foreground-muted">
                                    {whatsappText.inbox.selectThread}
                                </div>
                            )}
                        </section>
                    </div>
                )}
            </div>
        </ErpLayout>
    );
}
