import { Link } from '@inertiajs/react';

import { followUpText as text } from '../../../i18n/crm';
import { Lively } from '../../motion';
import { Avatar, DateBlock, Section } from '../../ui';
import { today } from '../dates';
import { endOf, FollowUpActions } from './FollowUpActions';
import { type FollowUp, isOpen } from './types';
import type { FollowUpAnswers } from './useFollowUpAnswers';

type Group = { id: string; title: string; tone: 'danger' | 'warning' | 'neutral'; rows: FollowUp[] };

/** Open follow-ups by urgency, on the firm's own day; the others as they come. */
export function groupByDay(rows: FollowUp[], now = today()): Group[] {
    const open = rows.filter(isOpen);
    const groups: Group[] = [
        { id: 'late', title: text.late, tone: 'danger', rows: open.filter(({ due_on }) => due_on < now) },
        { id: 'today', title: text.today, tone: 'warning', rows: open.filter(({ due_on }) => due_on === now) },
        { id: 'next', title: text.nextDays, tone: 'neutral', rows: open.filter(({ due_on }) => due_on > now) },
        { id: 'ended', title: text.ended, tone: 'neutral', rows: rows.filter((row) => !isOpen(row)) },
    ];
    return groups.filter((group) => group.rows.length > 0);
}

type RowProps = { followUp: FollowUp; tone: Group['tone']; answers: FollowUpAnswers };

function Responsible({ name }: { name: string | null }) {
    if (name) {
        return (
            <p className="flex w-48 shrink-0 items-center gap-2 text-sm text-foreground">
                <Avatar name={name} />
                <span className="truncate">{name}</span>
            </p>
        );
    }
    return (
        <div className="w-48 shrink-0">
            <p className="text-sm text-foreground">{text.noResponsible}</p>
            <p className="mt-0.5 text-xs text-foreground-muted">{text.administrators}</p>
        </div>
    );
}

function Row({ followUp, tone, answers }: RowProps) {
    const { sequence, contact_id, contact_name, opportunity_title } = followUp;
    const facts = [text.sequence(sequence), opportunity_title, endOf(followUp)].filter(Boolean);
    return (
        <li className="flex flex-wrap items-center gap-x-4 gap-y-2 py-3 first:pt-0 last:pb-0">
            <DateBlock date={followUp.due_on} tone={tone} />
            <div className="min-w-0 flex-1 basis-64">
                <Link
                    href={`/erp/crm/contacts/${contact_id}`}
                    className="ax-focus-ring rounded-sm text-sm font-medium [overflow-wrap:anywhere] text-foreground hover:underline"
                >
                    {contact_name}
                </Link>
                <p className="mt-0.5 text-xs [overflow-wrap:anywhere] text-foreground-muted">{facts.join(' · ')}</p>
            </div>
            <Responsible name={followUp.responsible_name} />
            <div className="flex w-36 justify-end empty:hidden">
                <FollowUpActions
                    followUp={followUp}
                    label={`${text.sequence(sequence)}, ${contact_name}`}
                    onEnded={answers.ended(followUp)}
                    onRefused={answers.refused}
                />
            </div>
        </li>
    );
}

/** The worklist. What is done or cancelled leaves it, and so does a group with nothing left. */
export function FollowUpList({ rows, answers }: { rows: FollowUp[]; answers: FollowUpAnswers }) {
    return (
        <Lively as="div" className="relative space-y-4">
            {groupByDay(rows).map((group) => (
                <Section key={group.id} title={group.title}>
                    <Lively className="relative divide-y divide-border">
                        {group.rows.map((followUp) => (
                            <Row key={followUp.id} followUp={followUp} tone={group.tone} answers={answers} />
                        ))}
                    </Lively>
                </Section>
            ))}
        </Lively>
    );
}
