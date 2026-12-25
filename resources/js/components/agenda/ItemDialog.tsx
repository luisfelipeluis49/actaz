import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { examinationStatusLabels, hearingModeLabels, hearingStatusLabels } from '../../i18n/hearings';
import { PublicationReviewWarning } from '../deadlines/PublicationReviews';
import { linkClass } from '../deadlines/surface';
import { Badge, Button, buttonClasses, Dialog, type Fact, Facts } from '../ui';
import { longDate } from './dates';
import { kindOf, placeOf, timeOn, TONES } from './kinds';
import { agendaStrings as t } from './strings';
import type { AgendaItem, TaskCard } from './types';

const DEADLINE_KINDS: Record<string, string> = {
    procedural: 'Processual',
    criminal: 'Processual penal',
    substantive: 'Material',
};

/** What only one kind of item has. */
function ownFacts(item: AgendaItem, task: TaskCard | undefined): Fact[] {
    switch (item.kind) {
        case 'deadline':
            return [{ label: t.item.kind, value: DEADLINE_KINDS[item.deadline_kind] ?? item.deadline_kind }];
        case 'hearing':
            return [
                { label: t.item.mode, value: hearingModeLabels[item.mode] ?? item.mode },
                { label: t.item.status, value: hearingStatusLabels[item.status] ?? item.status },
            ];
        case 'expert_examination':
            return [{ label: t.item.status, value: examinationStatusLabels[item.status] ?? item.status }];
        case 'appointment':
            return [
                { label: t.item.area, value: t.areas[item.area] },
                { label: t.item.notes, value: item.notes, wide: true },
            ];
        case 'task':
            return [
                { label: t.item.status, value: t.statuses[item.status] },
                { label: t.item.priority, value: t.priorities[item.priority] },
                { label: t.item.area, value: t.areas[item.area] },
                { label: t.item.description, value: task?.description, wide: true },
            ];
    }
}

function whenOf(item: AgendaItem): string | null {
    if (item.date === '') return null;
    const lasts = item.kind === 'appointment' && item.end_date !== item.date;
    const days = lasts ? `${longDate(item.date)} a ${longDate(item.end_date)}` : longDate(item.date);
    const time = lasts && !item.all_day ? `${item.start_time}–${item.end_time}` : timeOn(item, item.date);
    return [days, time].filter(Boolean).join(', ');
}

/** The way on from here: the deadline's own page, the room of a virtual hearing, or the case. */
function NextButton({ item }: { item: AgendaItem }) {
    if (item.kind === 'deadline') {
        return (
            <Link href={`/erp/juridico/prazos/${item.id}`} className={buttonClasses('primary')}>
                {t.item.openDeadline}
            </Link>
        );
    }
    if (item.kind !== 'hearing' || !item.link) return null;
    return (
        <a href={item.link} target="_blank" rel="noreferrer" className={buttonClasses('primary')}>
            {t.item.enterRoom}
        </a>
    );
}

function CaseLink({ item }: { item: AgendaItem }): ReactNode {
    if (!item.legal_case_id || !item.case_title) return item.case_title;
    return (
        <Link href={`/erp/juridico/cases/${item.legal_case_id}`} className={linkClass}>
            {item.case_title}
        </Link>
    );
}

/** A card of the board as an item of the agenda, for whoever may only read it. */
export function asItem(task: TaskCard): AgendaItem {
    const { due_on, assignee_id, assignee_name, ...rest } = task;
    const responsible = { responsible_user_id: assignee_id, responsible_name: assignee_name };
    return { ...rest, ...responsible, kind: 'task', date: due_on ?? '' };
}

type Props = { item: AgendaItem; task?: TaskCard; onClose: () => void };

/** Everything the agenda knows about something that is edited elsewhere, or that the person may only read. */
export function ItemDialog({ item, task, onClose }: Props) {
    const kind = kindOf(item);
    return (
        <Dialog
            open
            onClose={onClose}
            title={item.title}
            description={<Badge tone={TONES[kind]}>{t.kinds[kind]}</Badge>}
            footer={
                <>
                    <Button variant="secondary" onClick={onClose}>
                        {t.actions.close}
                    </Button>
                    <NextButton item={item} />
                </>
            }
        >
            <Facts
                missing={false}
                items={[
                    { label: item.kind === 'task' ? t.item.due : t.item.when, value: whenOf(item), wide: true },
                    { label: t.item.case, value: item.case_title && <CaseLink item={item} />, wide: true },
                    { label: t.item.responsible, value: item.responsible_name },
                    { label: t.item.place, value: placeOf(item) },
                    ...ownFacts(item, task),
                ]}
            />
            {item.kind === 'deadline' && <PublicationReviewWarning reviewId={item.publication_review_id} />}
        </Dialog>
    );
}
