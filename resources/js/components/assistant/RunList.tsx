import { useMemo, useRef } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import { Swap, useLively } from '../motion';
import { cn } from '../ui/cn';
import { useAssistantState } from './context';
import type { Place } from './places';
import { type Group, groupOf } from './runFacts';
import { TaskCard } from './TaskCard';
import type { AgentRun } from './types';
import { useKeptFocus } from './useKeptFocus';
import { useTitleKeys } from './useTitleKeys';

const GROUPS: Group[] = ['waiting', 'working', 'finished'];

type Card = { row: string; run: AgentRun };
type CardsOfGroup = { group: Group; cards: Card[] };

function inGroups(cards: Card[]): CardsOfGroup[] {
    const groups = GROUPS.map((group) => ({ group, cards: cards.filter(({ run }) => groupOf(run) === group) }));
    return groups.filter((group) => group.cards.length > 0);
}

/** Quiet in the panel; a section of its own on the page. */
function GroupTitle({ group, place }: { group: Group; place: Place }) {
    const onPage = place === 'page';
    const Heading = onPage ? 'h2' : 'h3';
    return (
        <li data-group={group} className={cn('list-none', onPage ? 'mt-6 pb-1' : 'mt-3 px-1')}>
            <Heading
                className={cn(
                    'whitespace-nowrap',
                    onPage
                        ? 'text-[1.0625rem] leading-snug font-semibold text-foreground'
                        : 'text-xs leading-5 font-medium text-foreground-muted',
                )}
            >
                <Swap value={group}>{text.panel.groups[group]}</Swap>
            </Heading>
        </li>
    );
}

type RunListProps = { runs: AgentRun[]; place: Place };

/** The cards of the runs. A card keeps its key from the press that asked for it on. */
function useCards(runs: AgentRun[]): Card[] {
    const known = useAssistantState((state) => state.rows);
    return useMemo(() => runs.map((run) => ({ run, row: known[run.id] ?? String(run.id) })), [runs, known]);
}

/**
 * The task cards by what they need: those that wait for the person, those at work, those that ended.
 * Titles and cards are rows of one list, so a card that changes group travels there.
 */
export function RunList({ runs, place }: RunListProps) {
    const list = useRef<HTMLUListElement>(null);
    const cards = useCards(runs);
    const groups = useMemo(() => inGroups(cards), [cards]);
    const titles = useTitleKeys(groups.map(({ group, cards: [first] }) => ({ group, first: first.row })));
    useLively(list);
    useKeptFocus(list);
    return (
        <ul
            ref={list}
            aria-label={text.panel.list}
            className={cn('relative flex flex-col gap-2', place === 'page' ? '-mt-6' : '-mt-3')}
        >
            {groups.flatMap(({ group, cards: inGroup }) => [
                <GroupTitle key={`title-${titles.get(group)}`} group={group} place={place} />,
                ...inGroup.map(({ row, run }) => <TaskCard key={row} row={row} run={run} place={place} />),
            ])}
        </ul>
    );
}

/** The tasks of one conversation, in the order they were asked, the newest first. */
export function SessionRuns({ runs }: { runs: AgentRun[] }) {
    const list = useRef<HTMLUListElement>(null);
    const cards = useCards(runs);
    useLively(list);
    useKeptFocus(list);
    return (
        <ul ref={list} aria-label={text.session.list} className="relative flex flex-col gap-3">
            {cards.map(({ row, run }) => (
                <TaskCard key={row} row={row} run={run} place="session" />
            ))}
        </ul>
    );
}
