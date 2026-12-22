import type { ReactNode } from 'react';

import { Lively } from '@/components/motion';
import { Badge, Section } from '@/components/ui';

import { dayInSaoPaulo, formatIsoDateBR } from '../../../i18n/cases';
import { hearingModeLabels, hearingTypeLabels, labelOf } from '../../../i18n/hearings';
import type { ExaminationView, HearingView } from '../../hearings/types';
import { DeadlineItem, type DeadlineRow, isOpenDeadline, isOpenTask, type TaskRow } from './CaseWork';
import DateRow from './DateRow';
import { type DateState, dueState, eventState, plural } from './dateState';

/** Late deadlines shown one by one; the rest of them are counted. */
const MOST_LATE = 3;

export interface CourtDates {
    hearings: HearingView[];
    examinations: ExaminationView[];
}

/** Something that waits for someone on a day. */
type Step = { day: string; row: ReactNode };

const inOrder = (steps: Step[]) => [...steps].sort((a, b) => a.day.localeCompare(b.day));
const line = (...parts: (string | null | undefined | false)[]) => parts.filter(Boolean).join(' · ');

function StepRow({ day, state, title, detail }: { day: string; state: DateState; title: string; detail: string }) {
    return (
        <DateRow
            date={day}
            tone={state.tone}
            title={title}
            detail={<p className="tabular-nums">{detail}</p>}
            end={<Badge tone={state.tone}>{state.label}</Badge>}
        />
    );
}

/** The deadlines already late, then the next one. The server sends them in the order of their fatal dates. */
function deadlineSteps(open: DeadlineRow[], today: string): Step[] {
    const late = open.filter(({ fatal_deadline }) => fatal_deadline < today).slice(0, MOST_LATE);
    const next = open.find(({ fatal_deadline }) => fatal_deadline >= today);
    return [...late, ...(next ? [next] : [])].map((deadline) => ({
        day: deadline.fatal_deadline,
        row: <DeadlineItem key={`deadline-${deadline.id}`} deadline={deadline} today={today} />,
    }));
}

function taskSteps(tasks: TaskRow[], today: string): Step[] {
    return tasks.filter(isOpenTask).flatMap(({ id, title, due_on, assignee_name }) => {
        if (!due_on) return [];
        const detail = line('Tarefa', `vence em ${formatIsoDateBR(due_on)}`, assignee_name);
        const row = (
            <StepRow key={`task-${id}`} day={due_on} state={dueState(due_on, today)} title={title} detail={detail} />
        );
        return [{ day: due_on, row }];
    });
}

/** "Conciliação/mediação (Art. 334 CPC)" → "Conciliação/mediação": the article is said where the hearing is kept. */
const withoutArticle = (label: string) => label.replace(/\s*\([^)]*\)$/, '');

function hearingSteps(hearings: HearingView[], today: string): Step[] {
    const coming = hearings.filter(({ status, date }) => status === 'scheduled' && date >= today);
    return coming.map(({ id, date, start_time, hearing_type, mode, location }) => ({
        day: `${date} ${start_time}`,
        row: (
            <StepRow
                key={`hearing-${id}`}
                day={date}
                state={eventState(date, today)}
                title={`Audiência: ${withoutArticle(labelOf(hearingTypeLabels, hearing_type))}`}
                detail={line(`${formatIsoDateBR(date)} às ${start_time}`, labelOf(hearingModeLabels, mode), location)}
            />
        ),
    }));
}

function examinationSteps(examinations: ExaminationView[], today: string): Step[] {
    return examinations.flatMap(({ id, expert_name, examination_date: day, ...rest }) => {
        if (!day || day < today) return [];
        const detail = line(
            formatIsoDateBR(day),
            rest.examination_time && `às ${rest.examination_time}`,
            rest.examination_place,
        );
        const title = `Perícia: ${expert_name}`;
        const row = (
            <StepRow key={`examination-${id}`} day={day} state={eventState(day, today)} title={title} detail={detail} />
        );
        return [{ day, row }];
    });
}

/** What waits for someone in this case, by day: late deadlines, then the nearest one of each kind. */
export default function NextSteps({
    deadlines,
    tasks,
    courtDates: { hearings, examinations },
    action,
}: {
    deadlines: DeadlineRow[];
    tasks: TaskRow[];
    courtDates: CourtDates;
    /** What to do when nothing is ahead. */
    action?: ReactNode;
}) {
    const today = dayInSaoPaulo();
    const open = deadlines.filter(isOpenDeadline);
    const nearest = [taskSteps(tasks, today), hearingSteps(hearings, today), examinationSteps(examinations, today)];
    const steps = inOrder([...deadlineSteps(open, today), ...nearest.flatMap((kind) => inOrder(kind).slice(0, 1))]);
    const more = open.filter(({ fatal_deadline }) => fatal_deadline < today).length - MOST_LATE;
    return (
        <Section title="O que vem a seguir" id="case-next">
            {steps.length === 0 && (
                <div className="flex flex-wrap items-center justify-between gap-3 text-sm text-foreground-muted">
                    <p>Nenhum prazo em aberto nem audiência marcada.</p>
                    {action}
                </div>
            )}
            {steps.length > 0 && (
                <Lively className="-my-3 divide-y divide-border">{steps.map(({ row }) => row)}</Lively>
            )}
            {more > 0 && (
                <p className="mt-4 text-sm text-foreground-muted">
                    E mais {plural(more, 'prazo vencido', 'prazos vencidos')} em “Prazos e tarefas”.
                </p>
            )}
        </Section>
    );
}
