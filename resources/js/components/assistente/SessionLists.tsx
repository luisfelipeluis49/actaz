import { Link } from '@inertiajs/react';
import { Fragment, type ReactNode, useState } from 'react';

import { assistantText as pageText, assistenteText as text } from '../../i18n/assistente';
import { relativeTimeBR } from '../../i18n/notifications';
import { conversationName } from '../assistant/wording';
import { Reveal } from '../motion';
import { Button, Section } from '../ui';

export interface PastSession {
    id: number;
    title: string;
    legal_case_id: number | null;
    updated_at: string;
}

export interface AuditSessionItem {
    id: number;
    user_id: number;
    legal_case_id: number | null;
    updated_at: string;
}

/** What a long list shows until it is asked for all of it. */
const SHOWN = 8;

/** The whole row is the link, and the link is only its name: the name travels into the title of the page. */
const wholeRow = "after:absolute after:inset-0 after:content-['']";
const linkClass =
    'ax-focus-ring rounded-sm decoration-foreground/25 underline-offset-3 transition-colors duration-150 hover:underline';

type RowsProps<T> = { items: T[]; children: (item: T) => ReactNode };

function Rows<T extends { id: number }>({ items, children }: RowsProps<T>) {
    const [all, setAll] = useState(false);
    const rows = (part: T[]) => (
        <ul className="divide-y divide-border">
            {part.map((item) => (
                <Fragment key={item.id}>{children(item)}</Fragment>
            ))}
        </ul>
    );
    const rest = items.slice(SHOWN);
    return (
        <div className="-mt-2 -mb-2.5">
            {rows(items.slice(0, SHOWN))}
            {rest.length > 0 && all && <Reveal className="border-t border-border">{rows(rest)}</Reveal>}
            {rest.length > 0 && !all && (
                <Reveal className="border-t border-border py-2">
                    <Button size="sm" variant="ghost" className="-ml-3.5" onClick={() => setAll(true)}>
                        {pageText.page.showMore(rest.length)}
                    </Button>
                </Reveal>
            )}
        </div>
    );
}

type PastSessionsProps = { sessions: PastSession[]; caseLabels: Map<number, string> };

/** Conversations whose tasks are no longer among the cards. */
export function PastSessions({ sessions, caseLabels }: PastSessionsProps) {
    const now = new Date();
    const caseOf = (id: number) => caseLabels.get(id) ?? `${text.linkedCase}${id}`;
    return (
        <Section title={pageText.page.past}>
            <Rows items={sessions}>
                {(session) => (
                    <li className="relative py-2.5">
                        <Link
                            href={`/erp/juridico/agentes/${session.id}`}
                            className={`${linkClass} ${wholeRow} block truncate text-sm font-medium text-foreground`}
                        >
                            {conversationName(session.title)}
                        </Link>
                        <p className="ax-dotted-line mt-0.5 flex text-xs leading-5 text-foreground-muted tabular-nums">
                            <span className="shrink-0">{relativeTimeBR(session.updated_at, now)}</span>
                            {session.legal_case_id !== null && (
                                <span className="truncate">{caseOf(session.legal_case_id)}</span>
                            )}
                        </p>
                    </li>
                )}
            </Rows>
        </Section>
    );
}

/** Everyone's sessions, for those who may audit them. */
export function AuditSessions({ items }: { items: AuditSessionItem[] }) {
    return (
        <Section title={text.firmAuditTitle} description={text.firmAuditHint}>
            <Rows items={items}>
                {(item) => (
                    <li className="flex items-baseline justify-between gap-6 py-2.5 text-sm">
                        <span className="min-w-0 text-foreground">
                            {text.sessionLabel}
                            {item.id} · {text.userLabel}
                            {item.user_id}
                            {item.legal_case_id !== null && ` · ${text.linkedCase}${item.legal_case_id}`}
                        </span>
                        <Link
                            href={`/erp/juridico/agentes/${item.id}/auditoria`}
                            className={`${linkClass} shrink-0 font-medium text-foreground`}
                        >
                            {text.openAudit}
                        </Link>
                    </li>
                )}
            </Rows>
        </Section>
    );
}
