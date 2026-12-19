import { Link } from '@inertiajs/react';
import { formatTimestampBR } from '../../i18n/cases';
import { funnelText, interactionDirections, interactionKinds, interactionText as text } from '../../i18n/crm';
import { InteractionForm } from './InteractionForm';
import {
    type InteractionLog,
    type InteractionMetadata,
    interactionAuthor,
    useInteractionLog,
    type VisibleInteraction,
} from './useInteractionLog';

export interface InteractionPage {
    data: (InteractionMetadata | VisibleInteraction)[];
    prev_page_url: string | null;
    next_page_url: string | null;
}

type Opportunities = { id: number; title: string }[];

function VisibleDetails(props: {
    entry: VisibleInteraction;
    label: string;
    date: string;
    canLog: boolean;
    log: InteractionLog;
    opportunities: Opportunities;
}) {
    const { entry, label, date } = props;
    return (
        <>
            <p className="text-foreground-muted">
                {interactionDirections[entry.direction]}
                {entry.corrects_interaction_id !== null && ` · ${text.correction}`}
                {entry.corrected && ` · ${text.corrected}`}
            </p>
            {entry.opportunity_id !== null && (
                <p className="text-foreground-muted">
                    {funnelText.linkedOpportunity}:{' '}
                    {props.opportunities.find(({ id }) => id === entry.opportunity_id)?.title}
                </p>
            )}
            <p className="whitespace-pre-wrap [overflow-wrap:anywhere]">{entry.summary ?? text.cleared}</p>
            {props.canLog && !entry.corrected && (
                <button
                    type="button"
                    className="ax-focus-ring rounded-sm py-1 text-sm text-foreground underline underline-offset-2"
                    aria-label={`${text.correct} ${label} · ${date}`}
                    onClick={(event) => props.log.beginCorrection(entry, event.currentTarget)}
                >
                    {text.correct}
                </button>
            )}
        </>
    );
}

type TimelineProps = { page: InteractionPage; canLog: boolean; log: InteractionLog; opportunities: Opportunities };

function Timeline({ page, ...rest }: TimelineProps) {
    if (page.data.length === 0) return <p className="text-sm text-foreground-muted">{text.empty}</p>;
    return (
        <ol className="divide-y divide-border">
            {page.data.map((entry, index) => {
                const date = formatTimestampBR(entry.occurred_at);
                const label = interactionKinds[entry.kind];
                return (
                    <li key={'id' in entry ? entry.id : `restricted-${index}`} className="space-y-1 py-3 text-sm">
                        <p className="font-medium text-foreground">{label}</p>
                        <p className="text-foreground-muted">
                            <time dateTime={entry.occurred_at}>{date}</time> · {interactionAuthor(entry)}
                        </p>
                        {'id' in entry ? (
                            <VisibleDetails entry={entry} label={label} date={date} {...rest} />
                        ) : (
                            <p className="text-foreground-muted">{text.restricted}</p>
                        )}
                    </li>
                );
            })}
        </ol>
    );
}

function Pagination({ page }: { page: InteractionPage }) {
    if (!page.prev_page_url && !page.next_page_url) return null;
    const link = 'ax-focus-ring rounded-sm text-foreground underline underline-offset-2';
    return (
        <nav aria-label={text.pagination} className="flex flex-wrap gap-4 text-sm">
            {page.prev_page_url && (
                <Link className={link} href={page.prev_page_url}>
                    {text.previous}
                </Link>
            )}
            {page.next_page_url && (
                <Link className={link} href={page.next_page_url}>
                    {text.next}
                </Link>
            )}
        </nav>
    );
}

export default function ContactInteractions({
    contactId,
    opportunities,
    page,
    canLog,
    legalAccess,
    requireOpportunity = false,
}: {
    contactId: number;
    opportunities: Opportunities;
    page: InteractionPage;
    canLog: boolean;
    legalAccess: boolean;
    /** Supervised members log only against an opportunity they assist (ADR 0032). */
    requireOpportunity?: boolean;
}) {
    const log = useInteractionLog({ contactId, opportunities, requireOpportunity });
    return (
        <section
            className="space-y-4 rounded-card border border-border bg-surface p-5 text-foreground shadow-elev-1 [overflow-wrap:anywhere]"
            aria-labelledby="interaction-timeline"
        >
            <h2 id="interaction-timeline" className="font-serif text-xl leading-tight text-foreground">
                {text.timeline}
            </h2>
            {canLog && (
                <InteractionForm
                    log={log}
                    opportunities={opportunities}
                    legalAccess={legalAccess}
                    requireOpportunity={requireOpportunity}
                />
            )}
            <Timeline page={page} canLog={canLog} log={log} opportunities={opportunities} />
            <Pagination page={page} />
        </section>
    );
}
