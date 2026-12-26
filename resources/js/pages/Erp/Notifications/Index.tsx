import { Head } from '@inertiajs/react';

import { FilterBar, InboxHeader, NotificationList } from '../../../components/notifications/NotificationInbox';
import { OutboxFailuresCard } from '../../../components/notifications/OutboxFailuresCard';
import { PreferencesCard } from '../../../components/notifications/PreferencesCard';
import type { NotificationsIndexProps } from '../../../components/notifications/types';
import ErpLayout from '../../../layouts/ErpLayout';
import FlashToast from '../../../components/FlashToast';

/** Notification inbox and delivery preferences (#101). */
export default function NotificationsIndex(props: NotificationsIndexProps) {
    const { notifications, unread_count: unreadCount, filter, preferences, outbox_recent_failures: failures } = props;
    return (
        <ErpLayout title="Notificações">
            <Head title="Notificações — ActaZ" />
            <div className="flex flex-col gap-6">
                <FlashToast />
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
