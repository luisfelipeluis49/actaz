import { Link, router } from '@inertiajs/react';
import { useState } from 'react';

import { GlassButton, type GlassButtonProps } from '../../components/liquid-glass';
import { Lively, Pop, Swap } from '../../components/motion';
import { Badge, Button, buttonClasses, Popover } from '../../components/ui';
import {
    badgeCount,
    INBOX_URL,
    type InAppNotification,
    MARK_ALL_URL,
    markReadUrl,
    notificationKindLabel,
    notificationKindTone,
    relativeTimeBR,
    safeLink,
    toDate,
    unreadCountText,
    unreadLabel,
} from '../../i18n/notifications';
import { ShellIcon } from './icons';

type BellProps = { notifications: InAppNotification[]; unreadCount: number };

const post = (url: string) => router.post(url, {}, { preserveScroll: true });

/** The clicked item disappears after the reload; keep focus inside the panel instead of on <body>. */
function focusPanelHeading(from: HTMLElement) {
    from.closest('[role="dialog"]')?.querySelector<HTMLElement>('[data-autofocus]')?.focus();
}

function ItemTitle({ item, onNavigate }: { item: InAppNotification; onNavigate: () => void }) {
    const href = safeLink(item.link_url);
    const className = 'text-sm font-semibold break-words text-foreground';
    if (!href) return <p className={className}>{item.title}</p>;
    return (
        <Link
            href={href}
            onClick={onNavigate}
            className={`ax-focus-ring rounded-sm underline-offset-2 hover:underline ${className}`}
        >
            {item.title}
        </Link>
    );
}

function BellItem({ item, onNavigate }: { item: InAppNotification; onNavigate: () => void }) {
    const created = toDate(item.created_at);
    return (
        <li className="flex flex-col gap-1.5 px-3 py-3" data-notification-id={item.id}>
            <div className="flex flex-wrap items-center gap-2">
                <Badge tone={notificationKindTone(item.kind)}>{notificationKindLabel(item.kind)}</Badge>
                <time dateTime={created?.toISOString()} className="text-xs text-foreground-muted tabular-nums">
                    {relativeTimeBR(item.created_at)}
                </time>
            </div>
            <ItemTitle item={item} onNavigate={onNavigate} />
            {item.body && <p className="line-clamp-2 text-sm break-words text-foreground-muted">{item.body}</p>}
            <Button
                variant="ghost"
                size="sm"
                className="self-start"
                aria-label={`Marcar como lida: ${item.title}`}
                onClick={(event) => {
                    focusPanelHeading(event.currentTarget);
                    post(markReadUrl(item.id));
                }}
            >
                Marcar como lida
            </Button>
        </li>
    );
}

function BellHeader({ unreadCount }: { unreadCount: number }) {
    return (
        <div className="mb-3 flex items-center justify-between gap-2">
            <div className="min-w-0">
                <h2
                    tabIndex={-1}
                    data-autofocus
                    className="font-serif text-lg leading-tight text-foreground outline-none"
                >
                    Notificações
                </h2>
                <p className="text-xs text-foreground-muted" data-bell="count">
                    <Swap value={unreadCount}>{unreadCountText(unreadCount)}</Swap>
                </p>
            </div>
            {unreadCount > 0 && (
                <Button
                    variant="secondary"
                    size="sm"
                    className="shrink-0"
                    onClick={(event) => {
                        focusPanelHeading(event.currentTarget);
                        post(MARK_ALL_URL);
                    }}
                >
                    Marcar todas
                </Button>
            )}
        </div>
    );
}

/** Scrollable list; it sits on the solid panel body, so no text is read on glass. */
function BellList({ notifications, onNavigate }: { notifications: InAppNotification[]; onNavigate: () => void }) {
    if (notifications.length === 0) {
        return (
            <p className="rounded-control border border-border bg-surface px-3 py-6 text-center text-sm text-foreground-muted">
                Nenhuma notificação não lida.
            </p>
        );
    }
    return (
        <Lively
            aria-label="Notificações não lidas"
            className="max-h-[min(60vh,28rem)] divide-y divide-border overflow-y-auto rounded-control border border-border bg-surface"
        >
            {notifications.map((item) => (
                <BellItem key={item.id} item={item} onNavigate={onNavigate} />
            ))}
        </Lively>
    );
}

type TriggerProps = GlassButtonProps & { unreadCount: number };

/** Forwards the Popover's aria-expanded / aria-controls / onClick to the real glass button. */
function BellTrigger({ unreadCount, ...popoverProps }: TriggerProps) {
    return (
        <span className="relative inline-flex shrink-0">
            <GlassButton
                {...popoverProps}
                aria-label={unreadLabel(unreadCount)}
                data-shell="notifications-button"
                icon={<ShellIcon name="bell" className="size-4" />}
                className="w-10 !px-0"
            />
            {unreadCount > 0 && (
                <Pop className="pointer-events-none absolute -top-1 -right-1">
                    <span
                        aria-hidden="true"
                        data-bell="badge"
                        className="inline-flex h-5 min-w-5 items-center justify-center rounded-pill bg-danger px-1 text-[0.6875rem] leading-none font-semibold text-danger-foreground tabular-nums"
                    >
                        <Swap value={badgeCount(unreadCount)}>{badgeCount(unreadCount)}</Swap>
                    </span>
                </Pop>
            )}
        </span>
    );
}

/**
 * Top-bar bell (#101): unread count on the trigger, a glass popover (chrome) with a solid list of
 * the latest unread notifications, mark-as-read actions and a link to the full inbox.
 */
export function NotificationBell({ notifications, unreadCount }: BellProps) {
    const [open, setOpen] = useState(false);
    const close = () => setOpen(false);
    return (
        <Popover
            trigger={<BellTrigger unreadCount={unreadCount} />}
            label="Notificações"
            align="end"
            open={open}
            onOpenChange={setOpen}
            className="w-[calc(100vw-1.5rem)] max-w-sm"
        >
            <div data-bell="body" className="-m-2 rounded-control bg-surface p-3 shadow-elev-1">
                <BellHeader unreadCount={unreadCount} />
                <BellList notifications={notifications} onNavigate={close} />
                <Link href={INBOX_URL} onClick={close} className={buttonClasses('secondary', 'sm', 'mt-3 w-full')}>
                    Ver todas as notificações
                </Link>
            </div>
        </Popover>
    );
}
