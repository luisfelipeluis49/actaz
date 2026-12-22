import { Link, router } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { assistantText as text } from '../../i18n/assistente';
import type { NavIconName } from '../../layouts/erp/nav';
import { NavIcon } from '../../layouts/erp/NavIcons';
import { DraftLintHints } from '../assistente/DraftLintHints';
import { Swap } from '../motion';
import { Button } from '../ui';
import { cn } from '../ui/cn';
import { actionTitle, draftOf, type Fact, factsOf } from './actionFacts';
import { useActions } from './context';
import { ErrorLine } from './ErrorLine';
import { Icon } from './icons';
import { Alive, Parting, Room, useJoining, useLife } from './rooms';
import { StateMark } from './StateMark';
import { textButton } from './styles';
import type { AgentProposal, AgentRun, Decision } from './types';
import { useRequest } from './useRequest';
import { Words } from './Words';

const ICONS: Record<string, NavIconName> = {
    create_task: 'checklist',
    create_appointment: 'calendar',
    register_interaction: 'message',
    log_time_entry: 'timer',
    save_vault_draft: 'pen',
    propose_memory: 'book',
    importar_arquivo_externo: 'cloud',
};

function Facts({ facts }: { facts: Fact[] }) {
    return (
        <dl className="grid grid-cols-[4.25rem_minmax(0,1fr)] gap-x-3 gap-y-1 text-[0.8125rem] leading-5">
            {facts.map(({ label, words, href, long, code }) => (
                <div key={label} className="contents">
                    <dt className="text-foreground-muted">{label}</dt>
                    <dd
                        className={cn(
                            'min-w-0 break-words text-foreground',
                            long && 'line-clamp-4 whitespace-pre-line',
                            code && 'font-mono text-xs leading-5 break-all',
                        )}
                    >
                        {href ? (
                            <Link href={href} className={textButton}>
                                {words}
                            </Link>
                        ) : (
                            words
                        )}
                    </dd>
                </div>
            ))}
        </dl>
    );
}

/** The text that would be saved, verbatim, and its checklist. */
function Draft({ proposal, content }: { proposal: AgentProposal; content: string }) {
    return (
        <div className="space-y-2">
            <details className="text-[0.8125rem]">
                <summary className="ax-focus-ring w-fit rounded-sm font-medium text-foreground">
                    {text.action.draft}
                </summary>
                <div
                    data-vault-draft-content
                    tabIndex={0}
                    role="region"
                    aria-label={text.action.draft}
                    className="ax-focus-ring mt-2 max-h-80 overflow-y-auto rounded-xl bg-surface p-3 leading-[1.6] break-words whitespace-pre-wrap text-foreground"
                >
                    {content}
                </div>
            </details>
            <DraftLintHints hints={proposal.draft_lint_hints} />
        </div>
    );
}

type DecideProps = { run: AgentRun; proposal: AgentProposal };

/** Only for this one action: nothing approves several, and nothing is approved by waiting. */
function Decide({ run, proposal }: DecideProps) {
    const actions = useActions();
    const { busy, error, start } = useRequest<Decision>();
    const decide = async (decision: Decision) => {
        if (busy) return;
        const outcome = await start(decision, () => actions.decide(run, proposal.id, decision));
        /* The page behind may list what was just created. */
        if (outcome.ok && decision === 'aprovar') router.reload();
    };
    return (
        <div>
            <div className="flex gap-1.5">
                <Button size="sm" loading={busy === 'aprovar'} onClick={() => void decide('aprovar')}>
                    {text.action.approve}
                </Button>
                <Button size="sm" variant="ghost" loading={busy === 'rejeitar'} onClick={() => void decide('rejeitar')}>
                    {text.action.reject}
                </Button>
            </div>
            <ErrorLine words={error} className="pt-2" />
        </div>
    );
}

/** The kind's icon while it waits, then the check of the finished record or the square of a refused one. */
function ActionMark({ proposal }: { proposal: AgentProposal }) {
    const { kind, status } = proposal;
    const [first] = useState(status);
    return (
        <span className="grid size-5 shrink-0 place-items-center">
            <Swap value={status}>
                {status === 'pending' ? (
                    <NavIcon name={ICONS[kind] ?? 'sparkles'} className="size-[1.125rem] text-foreground-muted" />
                ) : (
                    <StateMark
                        mark={status === 'approved' ? 'done' : 'stopped'}
                        drawn={status !== first}
                        className="size-5"
                    />
                )}
            </Swap>
        </span>
    );
}

/** A refused action is one line, so it says what was refused. */
function kindWords(proposal: AgentProposal): string {
    const { kind, status } = proposal;
    if (status === 'approved') return text.action.done[kind] ?? text.action.otherDone;
    if (status === 'rejected') return text.action.rejected(actionTitle(proposal));
    return text.action.kinds[kind] ?? text.action.otherKind;
}

/** The way to the finished record. It stands on the short line, so the title keeps the lines it had. */
function OpenRecord({ url }: { url: string }) {
    return (
        <Parting className="absolute -top-1 right-0">
            <Link
                href={url}
                data-action-open
                className="ax-pill-clear ax-focus-ring inline-flex h-7 items-center gap-1 rounded-full pr-2.5 pl-3 text-xs font-medium text-foreground"
            >
                {text.action.open}
                <Icon name="more" className="size-3.5" />
            </Link>
        </Parting>
    );
}

function ActionHead({ proposal }: { proposal: AgentProposal }) {
    const { status, executed_url: url } = proposal;
    const words = kindWords(proposal);
    return (
        <div className="relative flex items-start gap-2.5">
            <ActionMark proposal={proposal} />
            <div className="min-w-0 flex-1 overflow-x-clip">
                <p className="flex text-xs leading-5 text-foreground-muted">
                    <Words about={words}>{words}</Words>
                </p>
                {status !== 'rejected' && (
                    <Room>
                        <p className="text-sm leading-5 font-medium break-words text-foreground">
                            {actionTitle(proposal)}
                        </p>
                    </Room>
                )}
            </div>
            {status === 'approved' && url && <OpenRecord url={url} />}
        </div>
    );
}

/**
 * One action that waits for the person (#394): what will happen, in words, and two answers. Once
 * approved the same card is the finished record, with the way to it.
 */
export function ActionCard({ run, proposal }: DecideProps) {
    const ref = useRef<HTMLLIElement>(null);
    const life = useLife();
    useJoining(ref);
    const pending = proposal.status === 'pending';
    const facts = factsOf(proposal, run);
    const draft = draftOf(proposal);
    return (
        <li
            ref={ref}
            data-action={proposal.kind}
            data-status={proposal.status}
            className="list-none rounded-control border border-border bg-surface-subtle p-3"
        >
            <Alive life={life}>
                <ActionHead proposal={proposal} />
                {pending && (
                    <Room className="space-y-3 pt-2.5 pl-[1.875rem]">
                        {facts.length > 0 && <Facts facts={facts} />}
                        {draft !== null && <Draft proposal={proposal} content={draft} />}
                        {proposal.kind === 'importar_arquivo_externo' && (
                            <p className="text-xs leading-5 text-foreground-muted">{text.action.importWarning}</p>
                        )}
                        <Decide run={run} proposal={proposal} />
                    </Room>
                )}
            </Alive>
        </li>
    );
}

export function ActionList({ run, className }: { run: AgentRun; className?: string }) {
    return (
        <ul aria-label={text.action.list} className={cn('space-y-2', className)}>
            {run.proposals.map((proposal) => (
                <ActionCard key={proposal.id} run={run} proposal={proposal} />
            ))}
        </ul>
    );
}
