import { Link } from '@inertiajs/react';

import { assistantText as text, assistenteText } from '../../i18n/assistente';
import { NavIcon } from '../../layouts/erp/NavIcons';
import { Swap } from '../motion';
import type { AgentRun } from './types';
import { useNow } from './useNow';
import { elapsed } from './wording';

const linkClass =
    'ax-focus-ring inline-flex min-w-0 items-center gap-1.5 rounded-sm font-medium text-foreground underline decoration-foreground/25 underline-offset-3 transition-colors duration-150 hover:decoration-foreground';

/** What the task is about, as a way to it. */
function About({ run }: { run: AgentRun }) {
    const { case: legalCase, contact } = run;
    if (legalCase) {
        return (
            <Link href={`/erp/juridico/cases/${legalCase.id}`} className={linkClass}>
                <NavIcon name={legalCase.is_sealed ? 'lock' : 'briefcase'} className="size-3.5 shrink-0" />
                <span className="truncate">{legalCase.label}</span>
            </Link>
        );
    }
    if (!contact) return null;
    return (
        <Link href={`/erp/crm/contacts/${contact.id}`} className={linkClass}>
            <NavIcon name="user" className="size-3.5 shrink-0" />
            <span className="truncate">{contact.label}</span>
        </Link>
    );
}

function modeOf(run: AgentRun): string | null {
    return assistenteText.routingModeOptions.find(({ value }) => value === run.routing_mode)?.label ?? null;
}

/** Time spent, on a slow clock that is never read out by itself. */
function Elapsed({ run }: { run: AgentRun }) {
    const { about, words } = elapsed(run, useNow());
    const first = !run.case && !run.contact;
    return (
        <span aria-live="off" className="shrink-0 whitespace-nowrap tabular-nums">
            <Swap value={about}>{first ? words.charAt(0).toUpperCase() + words.slice(1) : words}</Swap>
        </span>
    );
}

/** One quiet line: the case or contact, the time it takes, how it reasons and what came with it. */
export function CardMeta({ run }: { run: AgentRun }) {
    const mode = modeOf(run);
    const files = run.attachments?.length ?? 0;
    return (
        <div className="ax-dotted-line flex min-w-0 items-center text-xs leading-5 text-foreground-muted">
            <About run={run} />
            <Elapsed run={run} />
            {mode && <span className="shrink-0">{mode}</span>}
            {files > 0 && <span className="shrink-0">{text.card.attachments(files)}</span>}
        </div>
    );
}
