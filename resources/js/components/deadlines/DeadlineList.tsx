import { Link } from '@inertiajs/react';
import { useId, useState } from 'react';

import type { WorkflowStatus } from '../../i18n/deadlineWorkflow';
import { Swap } from '../motion';
import { Avatar, Badge, Section } from '../ui';
import CalculationTrail, { type Calculation, formatPlainDateBR } from './CalculationTrail';
import { DatedGroups, DatedRow, DatedRows, type RowDate, RoomToggle } from './DatedRow';
import { PublicationReviewWarning, type PublicationReviewRow } from './PublicationReviews';
import WorkflowStatusBadge from './WorkflowStatusBadge';

/** How near the fatal date is, decided by the server against the calendar of the deadline's court. */
export type Urgency = 'overdue' | 'today' | 'upcoming' | 'later';

export interface DeadlineRow {
    id: number;
    title: string;
    kind: string;
    legal_case_id: number;
    case_title: string;
    case_number: string | null;
    assignee_name: string | null;
    /** The responsible person can no longer do the work (#519). */
    needs_assignee: boolean;
    /** Its publication went to another case and nobody checked it yet (#519). */
    publication_moved: boolean;
    soft_deadline: string;
    fatal_deadline: string;
    urgency: Urgency;
    calculation: Calculation | null;
    workflow_status: WorkflowStatus;
}

const URGENCY: Record<Urgency, { tone: RowDate['tone']; badge?: string }> = {
    overdue: { tone: 'danger', badge: 'Vencido' },
    today: { tone: 'danger', badge: 'Vence hoje' },
    upcoming: { tone: 'warning', badge: 'Até 5 dias úteis' },
    later: { tone: 'neutral' },
};

export const KIND_LABEL: Record<string, string> = {
    procedural: 'Processual',
    criminal: 'Processual penal',
    substantive: 'Material',
};

const GROUPS: { title: string; holds: Urgency[] }[] = [
    { title: 'Vencidos', holds: ['overdue'] },
    { title: 'Hoje e próximos 5 dias úteis', holds: ['today', 'upcoming'] },
    { title: 'Depois', holds: ['later'] },
];

/** The server sends at most this many rows, the nearest first. */
const MOST_ROWS = 500;

const some = (count: number, one: string, many: string) => count > 0 && `${count} ${count === 1 ? one : many}`;

/** "14 em aberto, 2 vencidos, 1 vence hoje, 3 nos próximos 5 dias úteis". */
export function deadlinesInWords(deadlines: DeadlineRow[]): string {
    const count = (urgency: Urgency) => deadlines.filter((deadline) => deadline.urgency === urgency).length;
    const total = deadlines.length;
    if (total === 0) return 'Nenhum em aberto';
    return [
        total < MOST_ROWS ? `${total} em aberto` : `Os ${MOST_ROWS} mais próximos em aberto`,
        some(count('overdue'), 'vencido', 'vencidos'),
        some(count('today'), 'vence hoje', 'vencem hoje'),
        some(count('upcoming'), 'nos próximos 5 dias úteis', 'nos próximos 5 dias úteis'),
    ]
        .filter(Boolean)
        .join(', ');
}

function CaseLine({ deadline }: { deadline: DeadlineRow }) {
    const { legal_case_id, case_number, case_title } = deadline;
    const link = 'ax-focus-ring relative z-10 rounded-sm transition-colors hover:text-foreground hover:underline';
    return (
        <p className="flex min-w-0 gap-2">
            {case_number ? (
                <>
                    <Link href={`/erp/juridico/cases/${legal_case_id}`} className={`${link} shrink-0 font-mono`}>
                        {case_number}
                    </Link>
                    <span className="truncate">{case_title}</span>
                </>
            ) : (
                <Link href={`/erp/juridico/cases/${legal_case_id}`} className={`${link} truncate`}>
                    {case_title}
                </Link>
            )}
        </p>
    );
}

function DeadlineFacts({ deadline }: { deadline: DeadlineRow }) {
    const { urgency, soft_deadline, assignee_name, workflow_status } = deadline;
    const { tone, badge } = URGENCY[urgency];
    return (
        <div className="order-last flex w-full flex-wrap items-center gap-x-4 gap-y-2 pl-15 lg:order-none lg:w-auto lg:pl-0">
            <div className="space-y-1 lg:w-34">
                {badge && <Badge tone={tone}>{badge}</Badge>}
                <p className="text-xs text-foreground-muted tabular-nums">Interno {formatPlainDateBR(soft_deadline)}</p>
            </div>
            <p className="flex min-w-0 items-center gap-2 text-[0.8125rem] lg:w-38">
                {assignee_name && <Avatar name={assignee_name} />}
                <span className={assignee_name ? 'truncate' : 'text-foreground-muted'}>
                    {assignee_name ?? 'Sem responsável'}
                </span>
            </p>
            <div className="lg:w-29">
                <WorkflowStatusBadge status={workflow_status} />
            </div>
        </div>
    );
}

/** Under the name: the case, and what is wrong with the deadline. */
function RowDetail({ deadline, review }: { deadline: DeadlineRow; review?: PublicationReviewRow }) {
    const { needs_assignee, assignee_name, publication_moved } = deadline;
    return (
        <>
            <CaseLine deadline={deadline} />
            {needs_assignee && (
                <p className="font-medium text-warning-emphasis">
                    {assignee_name ? 'Precisa de novo responsável' : 'Precisa de responsável'}
                </p>
            )}
            {publication_moved && (
                <p className="font-medium text-warning-emphasis">
                    A publicação deste prazo foi movida para outro processo
                </p>
            )}
            <PublicationReviewWarning reviewId={review?.id} kind={review?.kind} />
        </>
    );
}

function DeadlineItem({ deadline, review }: { deadline: DeadlineRow; review?: PublicationReviewRow }) {
    const [open, setOpen] = useState(false);
    const room = useId();
    const { title, kind, fatal_deadline, urgency, calculation } = deadline;
    const label = `Memória de cálculo: ${title}`;
    return (
        <DatedRow
            date={{
                day: fatal_deadline,
                tone: URGENCY[urgency].tone,
                label: `Prazo fatal: ${formatPlainDateBR(fatal_deadline)}`,
            }}
            name={title}
            href={`/erp/juridico/prazos/${deadline.id}`}
            kind={KIND_LABEL[kind] ?? kind}
            detail={<RowDetail deadline={deadline} review={review} />}
            end={
                calculation ? (
                    <RoomToggle open={open} onToggle={() => setOpen(!open)} room={room} label={label} />
                ) : (
                    <span className="size-8" />
                )
            }
            room={
                open &&
                calculation && {
                    id: room,
                    label,
                    content: <CalculationTrail calculation={calculation} />,
                }
            }
        >
            <DeadlineFacts deadline={deadline} />
        </DatedRow>
    );
}

/** Open deadlines by how near they are; each row opens its calculation in place. */
export function DeadlineList({ deadlines, reviews }: { deadlines: DeadlineRow[]; reviews: PublicationReviewRow[] }) {
    const groups = GROUPS.map(({ title, holds }) => ({
        title,
        rows: deadlines.filter(({ urgency }) => holds.includes(urgency)),
    }));
    return (
        <DatedGroups>
            {groups
                .filter(({ rows }) => rows.length > 0)
                .map(({ title, rows }) => (
                    <Section key={title} title={<GroupTitle title={title} count={rows.length} />}>
                        <DatedRows className="-my-3">
                            {rows.map((deadline) => (
                                <DeadlineItem
                                    key={deadline.id}
                                    deadline={deadline}
                                    review={reviews.find(({ deadline_id }) => deadline_id === deadline.id)}
                                />
                            ))}
                        </DatedRows>
                    </Section>
                ))}
        </DatedGroups>
    );
}

function GroupTitle({ title, count }: { title: string; count: number }) {
    return (
        <span className="inline-flex items-baseline gap-2">
            {title}{' '}
            <Swap value={count} className="text-sm font-normal text-foreground-muted tabular-nums">
                {count}
            </Swap>
        </span>
    );
}
