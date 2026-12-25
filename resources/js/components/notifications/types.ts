import type { InAppNotification } from '../../i18n/notifications';

export type NotificationFilter = 'all' | 'unread';

export type NotificationPage = {
    items: InAppNotification[];
    page: number;
    per_page: number;
    total: number;
    has_more: boolean;
};

export type DeliveryMode = 'in_app_only' | 'email' | 'daily_digest';

export type NotificationPreferences = {
    delivery_mode: DeliveryMode;
    deadline_soft_lead_days: number;
    deadline_fatal_lead_days: number;
    hearing_lead_hours: number;
    notify_publication_reviews: boolean;
    notify_stagnation_alerts: boolean;
    notify_deadline_workflow: boolean;
    notify_deadline_reminders: boolean;
    notify_calendar_proposals: boolean;
    notify_hearings: boolean;
    notify_client_activity: boolean;
};

export type EventToggle = Extract<keyof NotificationPreferences, `notify_${string}`>;
export type LeadField = 'deadline_soft_lead_days' | 'deadline_fatal_lead_days' | 'hearing_lead_hours';

export type OutboxFailure = {
    id: number;
    category: string;
    status: string;
    attempts: number;
    max_attempts: number;
    last_error: string | null;
    updated_at: string | number;
};

export type NotificationsIndexProps = {
    notifications: NotificationPage;
    unread_count: number;
    filter: NotificationFilter;
    preferences: NotificationPreferences;
    outbox_recent_failures: OutboxFailure[];
    status?: string | null;
};

export const inboxUrl = (filter: NotificationFilter, page = 1) =>
    page > 1 ? `/erp/notificacoes?filter=${filter}&page=${page}` : `/erp/notificacoes?filter=${filter}`;
