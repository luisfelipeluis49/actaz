import { useState } from 'react';

import { formatTimestampBR } from '../../../i18n/cases';
import { interactionDirections, interactionKinds, interactionText as text } from '../../../i18n/crm-contact';
import { Lively, Unfold } from '../../motion';
import { Badge, Button, cn, Section } from '../../ui';
import { CrmIcon } from '../icons';
import { InteractionButtons, InteractionForm, type InteractionFormProps } from './InteractionForm';
import { type Interaction, interactionAuthor, keyOf, type VisibleInteraction } from './interactions';
import type { Timeline } from './useTimeline';

/** The history opens with its latest entries, so what follows it on the page stays near. */
const FIRST = 6;

/** One line that turns into the whole form, right above the history it adds to. */
function Composer(props: InteractionFormProps) {
    const { log } = props;
    return (
        <Unfold
            label={text.add}
            open={log.place === 'inline'}
            onOpenChange={(open) => (open ? log.open('inline') : log.close())}
            className="rounded-card border border-border bg-surface-subtle"
            trigger={(control) => (
                <button
                    {...control}
                    type="button"
                    className="ax-focus-ring flex h-11 w-full cursor-text items-center gap-3 rounded-control border border-border-strong bg-input px-3.5 text-left text-sm text-foreground-muted transition-colors hover:border-foreground-muted"
                >
                    <CrmIcon name="pen" />
                    <span className="truncate">{text.composer}</span>
                </button>
            )}
        >
            {() => (
                <>
                    <InteractionForm {...props} />
                    <div className="mt-5 flex justify-end gap-2">
                        <InteractionButtons log={log} size="sm" />
                    </div>
                </>
            )}
        </Unfold>
    );
}

type EntryProps = { entry: Interaction; opportunity?: string; onCorrect?: (entry: VisibleInteraction) => void };

function EntryTitle({ entry, onCorrect }: Omit<EntryProps, 'opportunity'>) {
    const label = interactionKinds[entry.kind];
    const visible = 'id' in entry ? entry : null;
    return (
        <div className="flex min-h-8 flex-wrap items-center gap-x-2 gap-y-1">
            <p className="font-medium text-foreground">{label}</p>
            {visible && <p className="text-foreground-muted">{interactionDirections[visible.direction]}</p>}
            {visible && visible.corrects_interaction_id !== null && <Badge tone="info">{text.correction}</Badge>}
            {visible?.corrected && <Badge>{text.corrected}</Badge>}
            {visible && !visible.corrected && onCorrect && (
                <Button
                    variant="ghost"
                    size="sm"
                    className="-mr-3.5 ml-auto text-foreground-muted hover:text-foreground"
                    aria-label={`${text.correct} ${label} · ${formatTimestampBR(entry.occurred_at)}`}
                    onClick={() => onCorrect(visible)}
                >
                    {text.correct}
                </Button>
            )}
        </div>
    );
}

function Entry({ entry, opportunity, onCorrect }: EntryProps) {
    const visible = 'id' in entry ? entry : null;
    const words = visible ? (visible.summary ?? text.cleared) : text.restricted;
    const quiet = !visible || visible.summary === null || visible.corrected;
    return (
        <li
            data-interaction={keyOf(entry)}
            className="relative flex gap-3.5 pb-5 text-sm before:absolute before:top-10 before:bottom-1 before:left-[1.0625rem] before:w-px before:bg-border last:pb-0 last:before:hidden"
        >
            <span className="grid size-9 shrink-0 place-items-center rounded-full bg-surface-subtle text-foreground-muted">
                <CrmIcon name={visible ? entry.kind : 'lock'} />
            </span>
            <div className="min-w-0 flex-1">
                <EntryTitle entry={entry} onCorrect={onCorrect} />
                <p
                    className={cn(
                        'max-w-[75ch] leading-relaxed [overflow-wrap:anywhere] whitespace-pre-wrap',
                        quiet ? 'text-foreground-muted' : 'text-foreground',
                    )}
                >
                    {words}
                </p>
                <p className="mt-1 text-xs text-foreground-muted">
                    <time dateTime={entry.occurred_at} className="tabular-nums">
                        {formatTimestampBR(entry.occurred_at)}
                    </time>
                    {[interactionAuthor(entry), opportunity].filter(Boolean).map((part) => ` · ${part}`)}
                </p>
            </div>
        </li>
    );
}

type TimelineProps = InteractionFormProps & {
    timeline: Timeline;
    canLog: boolean;
    /** Every opportunity of the contact, to name the one an entry belongs to. */
    linked: { id: number; title: string }[];
};

function Entries({ timeline, canLog, linked, log }: TimelineProps) {
    const [all, setAll] = useState(false);
    const { entries, hasOlder, loading, readOlder } = timeline;
    const shown = all ? entries : entries.slice(0, FIRST);
    const titleOf = (entry: Interaction) =>
        'id' in entry ? linked.find(({ id }) => id === entry.opportunity_id)?.title : undefined;
    if (entries.length === 0) {
        return (
            <div className="text-sm">
                <p className="font-medium text-foreground">{text.empty}</p>
                <p className="mt-1 text-foreground-muted">{text.emptyHint}</p>
            </div>
        );
    }
    const more = () => (shown.length < entries.length ? setAll(true) : readOlder());
    return (
        <>
            <Lively as="ol">
                {shown.map((entry) => (
                    <Entry
                        key={keyOf(entry)}
                        entry={entry}
                        opportunity={titleOf(entry)}
                        onCorrect={canLog ? log.correct : undefined}
                    />
                ))}
            </Lively>
            {(shown.length < entries.length || hasOlder) && (
                <Button variant="ghost" size="sm" className="mt-3 -ml-3.5" loading={loading} onClick={more}>
                    {text.older}
                </Button>
            )}
        </>
    );
}

/** What was said and done with the contact, newest first, with the line to add to it on top. */
export function InteractionTimeline(props: TimelineProps) {
    return (
        <Section title={text.timeline}>
            <div className="space-y-6">
                {props.canLog && <Composer {...props} />}
                <div className="relative">
                    <Entries {...props} />
                </div>
            </div>
            <p role="status" className="sr-only">
                {props.log.status}
            </p>
        </Section>
    );
}
