import { useState } from 'react';

import { formatIsoDateBR } from '../../../i18n/cases';
import { followUpStatuses, followUpText as text } from '../../../i18n/crm';
import { Lively, Reveal, Swap } from '../../motion';
import { Button, DateBlock, Notice, Section } from '../../ui';
import { endOf, FollowUpActions, FollowUpBadge } from './FollowUpActions';
import { type FollowUp, isOpen } from './types';
import { type FollowUpAnswers, useFollowUpAnswers } from './useFollowUpAnswers';

type SectionProps = {
    followUps: FollowUp[];
    /** Opens the page's own interaction form. */
    onInteraction: () => void;
};

const ENDED_BUTTON = 'ended-follow-ups';

type RowProps = Pick<SectionProps, 'onInteraction'> & {
    followUp: FollowUp;
    answers: FollowUpAnswers;
    /** The one to deal with now: its button is in sight. */
    next: boolean;
};

function OpenRow({ followUp, answers, onInteraction, next }: RowProps) {
    const { sequence, opportunity_title, responsible_name, status } = followUp;
    const actions = (
        <FollowUpActions
            followUp={followUp}
            label={`${text.sequence(sequence)}, ${opportunity_title}`}
            quiet={!next}
            onEnded={answers.ended(followUp)}
            onRefused={answers.refused}
            onInteraction={onInteraction}
        />
    );
    return (
        <li className="flex items-start gap-3 py-3 first:pt-0">
            <DateBlock date={followUp.due_on} tone={status === 'due' ? 'warning' : 'neutral'} />
            <div className="min-w-0 flex-1 text-sm">
                <p className="flex flex-wrap items-center gap-2 font-medium text-foreground">
                    {text.sequence(sequence)}
                    <FollowUpBadge status={status} />
                </p>
                <p className="mt-0.5 text-xs [overflow-wrap:anywhere] text-foreground-muted">
                    {opportunity_title} · {responsible_name ?? text.noResponsible}
                </p>
                {next && <div className="mt-2 empty:hidden">{actions}</div>}
            </div>
            {!next && actions}
        </li>
    );
}

function EndedRow({ followUp }: { followUp: FollowUp }) {
    return (
        <li className="py-2">
            <p className="text-sm text-foreground">
                {text.sequence(followUp.sequence)}, {formatIsoDateBR(followUp.due_on)}
            </p>
            <p className="mt-0.5 text-xs [overflow-wrap:anywhere] text-foreground-muted">
                {endOf(followUp) || followUpStatuses[followUp.status]} · {followUp.opportunity_title}
            </p>
        </li>
    );
}

function Ended({ followUps }: { followUps: FollowUp[] }) {
    const [shown, setShown] = useState(false);
    if (followUps.length === 0) return null;
    const label = shown ? text.hideEnded : text.showEnded(followUps.length);
    return (
        <div>
            <Button
                id={ENDED_BUTTON}
                variant="ghost"
                size="sm"
                className="-ml-3.5"
                aria-expanded={shown}
                onClick={() => setShown((last) => !last)}
            >
                <Swap value={label}>{label}</Swap>
            </Button>
            {shown && (
                <Reveal>
                    <ul className="divide-y divide-border">
                        {followUps.map((followUp) => (
                            <EndedRow key={followUp.id} followUp={followUp} />
                        ))}
                    </ul>
                </Reveal>
            )}
        </div>
    );
}

/** How to talk to the lead, or who may act, whichever concerns the reader. */
function Guidance({ open }: { open: FollowUp[] }) {
    if (open.length === 0) return null;
    const words = open.some(({ can_handle }) => can_handle) ? text.guidance : text.viewOnly;
    return <p className="text-xs leading-relaxed text-foreground-muted">{words}</p>;
}

/** The reminders to talk to this contact again: what is open, and on request what has ended. */
export function ContactFollowUps({ followUps, onInteraction }: SectionProps) {
    const open = followUps.filter(isOpen);
    const answers = useFollowUpAnswers(open, ENDED_BUTTON);
    return (
        <Section title={text.section} description={open.length > 0 && text.intro}>
            <div className="space-y-3">
                {answers.error && (
                    <Notice tone="danger" role="alert">
                        {answers.error}
                    </Notice>
                )}
                {open.length === 0 && <p className="text-sm text-foreground-muted">{text.noneOpen}</p>}
                <Lively as="ol" className="relative divide-y divide-border">
                    {open.map((followUp, index) => (
                        <OpenRow key={followUp.id} {...{ followUp, answers, onInteraction }} next={index === 0} />
                    ))}
                </Lively>
                <Guidance open={open} />
                <Ended followUps={followUps.filter((followUp) => !isOpen(followUp))} />
            </div>
            <p role="status" className="sr-only">
                {answers.notice}
            </p>
        </Section>
    );
}
