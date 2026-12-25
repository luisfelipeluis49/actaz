import { Link } from '@inertiajs/react';

import { deadlineBadge, inicioText } from '../../i18n/inicio';
import { WAITING_LIST } from '../deadlines/NeedsAssignee';
import { Badge, type BadgeTone, buttonClasses, DateBlock, Section, SectionLink } from '../ui';
import { HomeRow, QuietEmpty } from './HomeRow';
import type { HomeDeadline } from './types';

const text = inicioText.deadlines;

type Tone = Extract<BadgeTone, 'danger' | 'warning' | 'neutral'>;

function toneOf({ state, internal_date }: HomeDeadline, today: string): Tone {
    if (state === 'overdue' || state === 'fatal') return 'danger';
    return state === 'warning' || internal_date <= today ? 'warning' : 'neutral';
}

function CaseLine({ deadline: { case: legalCase, needs_assignee } }: { deadline: HomeDeadline }) {
    if (!legalCase) return null;
    return (
        <>
            {needs_assignee && <span className="font-medium text-warning-emphasis">{text.needsAssignee} · </span>}
            {legalCase.is_sealed && <span className="font-medium text-warning-emphasis">{text.sealed} · </span>}
            <span className="tabular-nums">{legalCase.label}</span>
        </>
    );
}

/** All of the open deadlines count here, not only the six below. */
function WaitingLine({ count }: { count: number }) {
    if (count === 0) return null;
    return (
        <p className="mb-3 text-sm font-medium">
            <Link href={WAITING_LIST} className="text-warning-emphasis underline underline-offset-2">
                {text.waiting(count)}
            </Link>
        </p>
    );
}

/** The nearest open deadlines, the overdue ones first. */
export function HomeDeadlines({
    deadlines,
    waiting,
    today,
    canCreate,
}: {
    deadlines: HomeDeadline[];
    /** How many of all the open deadlines need a responsible person. */
    waiting: number;
    today: string;
    canCreate: boolean;
}) {
    const create = canCreate && (
        <Link href="/erp/juridico/prazos/novo" className={buttonClasses('secondary', 'sm')}>
            {text.create}
        </Link>
    );
    return (
        <Section title={text.title} actions={<SectionLink href="/erp/juridico/prazos">{text.all}</SectionLink>}>
            <WaitingLine count={waiting} />
            {deadlines.length === 0 && <QuietEmpty action={create}>{text.empty}</QuietEmpty>}
            <ul className="divide-y divide-border">
                {deadlines.map((deadline) => {
                    const tone = toneOf(deadline, today);
                    return (
                        <HomeRow
                            key={deadline.id}
                            href={deadline.href}
                            title={deadline.title}
                            lead={<DateBlock date={deadline.fatal_date} tone={tone} />}
                            detail={<CaseLine deadline={deadline} />}
                            badge={<Badge tone={tone}>{deadlineBadge(deadline, today)}</Badge>}
                        />
                    );
                })}
            </ul>
        </Section>
    );
}
