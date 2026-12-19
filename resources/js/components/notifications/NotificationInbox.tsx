import { Link, router } from '@inertiajs/react';

import { Badge, Button, buttonClasses, Card, cn } from '../ui';
import {
    formatDateTimeBR,
    type InAppNotification,
    MARK_ALL_URL,
    markReadUrl,
    notificationKindLabel,
    notificationKindTone,
    safeLink,
    toDate,
    unreadCountText,
} from '../../i18n/notifications';
import { inboxUrl, type NotificationFilter, type NotificationPage } from './types';

const post = (url: string) => router.post(url, {}, { preserveScroll: true });
const focusInboxTitle = () => document.getElementById('inbox-title')?.focus();
const markRead = (url: string) => {
    focusInboxTitle();
    post(url);
};

const FILTERS: { value: NotificationFilter; label: string }[] = [
    { value: 'all', label: 'Todas' },
    { value: 'unread', label: 'Não lidas' },
];

export function InboxHeader({ unreadCount }: { unreadCount: number }) {
    return (
        <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2">
                <h2 id="inbox-title" tabIndex={-1} className="font-serif text-xl text-foreground outline-none">
                    Caixa de entrada
                </h2>
                <Badge tone={unreadCount > 0 ? 'info' : 'neutral'} data-inbox="unread-badge">
                    {unreadCountText(unreadCount)}
                </Badge>
            </div>
            {unreadCount > 0 && (
                <Button variant="secondary" size="sm" onClick={() => markRead(MARK_ALL_URL)}>
                    Marcar todas como lidas
                </Button>
            )}
        </div>
    );
}

export function FilterBar({ filter }: { filter: NotificationFilter }) {
    return (
        <nav aria-label="Filtrar notificações" className="flex gap-2">
            {FILTERS.map((option) => {
                const current = option.value === filter;
                return (
                    <Link
                        key={option.value}
                        href={inboxUrl(option.value)}
                        aria-current={current ? 'page' : undefined}
                        className={buttonClasses(current ? 'primary' : 'secondary', 'sm')}
                    >
                        {option.label}
                    </Link>
                );
            })}
        </nav>
    );
}

function ItemText({ item }: { item: InAppNotification }) {
    const href = safeLink(item.link_url);
    const title = 'text-base font-semibold break-words text-foreground';
    return (
        <>
            {href ? (
                <Link href={href} className={cn('ax-focus-ring rounded-sm underline-offset-2 hover:underline', title)}>
                    {item.title}
                </Link>
            ) : (
                <p className={title}>{item.title}</p>
            )}
            {item.body && <p className="text-sm break-words whitespace-pre-line text-foreground-muted">{item.body}</p>}
        </>
    );
}

function InboxItem({ item }: { item: InAppNotification }) {
    const unread = !item.read_at;
    const created = toDate(item.created_at);
    return (
        <li
            data-notification-id={item.id}
            data-unread={unread ? 'true' : 'false'}
            className={cn('flex gap-3 px-4 py-4 sm:px-5', unread && 'bg-surface-subtle')}
        >
            <span
                aria-hidden="true"
                className={cn('mt-2 size-2.5 shrink-0 rounded-pill', unread ? 'bg-info' : 'bg-transparent')}
            />
            <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                <div className="flex flex-wrap items-center gap-2">
                    {unread && <span className="sr-only">Não lida.</span>}
                    <Badge tone={notificationKindTone(item.kind)}>{notificationKindLabel(item.kind)}</Badge>
                    <time dateTime={created?.toISOString()} className="text-xs text-foreground-muted tabular-nums">
                        {formatDateTimeBR(item.created_at)}
                    </time>
                    {!unread && <span className="text-xs text-foreground-muted">Lida</span>}
                </div>
                <ItemText item={item} />
                {unread && (
                    <Button
                        variant="ghost"
                        size="sm"
                        className="self-start"
                        aria-label={`Marcar como lida: ${item.title}`}
                        onClick={() => markRead(markReadUrl(item.id))}
                    >
                        Marcar como lida
                    </Button>
                )}
            </div>
        </li>
    );
}

function Pagination({ page, filter }: { page: NotificationPage; filter: NotificationFilter }) {
    if (page.page <= 1 && !page.has_more) return null;
    return (
        <nav aria-label="Paginação das notificações" className="flex items-center justify-between gap-2 px-4 py-3">
            {page.page > 1 ? (
                <Link href={inboxUrl(filter, page.page - 1)} rel="prev" className={buttonClasses('secondary', 'sm')}>
                    Anterior
                </Link>
            ) : (
                <span />
            )}
            <span className="text-sm text-foreground-muted tabular-nums">Página {page.page}</span>
            {page.has_more ? (
                <Link href={inboxUrl(filter, page.page + 1)} rel="next" className={buttonClasses('secondary', 'sm')}>
                    Próxima
                </Link>
            ) : (
                <span />
            )}
        </nav>
    );
}

export function NotificationList({ page, filter }: { page: NotificationPage; filter: NotificationFilter }) {
    const empty = filter === 'unread' ? 'Nenhuma notificação não lida.' : 'Nenhuma notificação por enquanto.';
    return (
        <Card as="section" aria-label="Lista de notificações" className="overflow-hidden">
            {page.items.length === 0 ? (
                <p className="px-5 py-10 text-center text-sm text-foreground-muted">{empty}</p>
            ) : (
                <ul className="divide-y divide-border">
                    {page.items.map((item) => (
                        <InboxItem key={item.id} item={item} />
                    ))}
                </ul>
            )}
            <Pagination page={page} filter={filter} />
        </Card>
    );
}
