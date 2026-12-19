import { Head, usePage } from '@inertiajs/react';

import { FilterBar, InboxHeader, NotificationList } from '../../../components/notifications/NotificationInbox';
import { OutboxFailuresCard } from '../../../components/notifications/OutboxFailuresCard';
import { PreferencesCard } from '../../../components/notifications/PreferencesCard';
import type { NotificationsIndexProps } from '../../../components/notifications/types';
import ErpLayout from '../../../layouts/ErpLayout';

function StatusBanner() {
    const { status } = usePage<{ status?: string | null }>().props;
    if (!status) return null;
    return (
        <p
            role="status"
            className="rounded-card border border-success bg-success-subtle px-4 py-3 text-sm font-medium text-success-emphasis"
        >
            {status}
        </p>
    );
}

/** Notification inbox and delivery preferences (#101). */
export default function NotificationsIndex(props: NotificationsIndexProps) {
    const { notifications, unread_count: unreadCount, filter, preferences, outbox_recent_failures: failures } = props;
    return (
        <ErpLayout title="Notificações">
            <Head title="Notificações — ActaZ" />
            <div className="flex flex-col gap-6">
                <StatusBanner />
                <section aria-labelledby="inbox-title" className="flex flex-col gap-4">
                    <InboxHeader unreadCount={unreadCount} />
                    <FilterBar filter={filter} />
                    <NotificationList page={notifications} filter={filter} />
                </section>
                <PreferencesCard preferences={preferences} />
                <OutboxFailuresCard failures={failures ?? []} />
            </div>
        </ErpLayout>
    );
}
