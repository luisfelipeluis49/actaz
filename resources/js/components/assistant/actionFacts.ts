/** What an action will do, in short lines: every field we know by its name, never the raw data. */
import { assistantText as text } from '../../i18n/assistente';
import { interactionDirections, interactionKinds } from '../../i18n/crm-contact';
import { vaultPtBR } from '../../i18n/vault';
import type { AgentProposal, AgentRun } from './types';

export type Fact = { label: string; words: string; href?: string; long?: boolean; code?: boolean };

type Payload = Record<string, unknown>;

const { facts: labels } = text.action;

const wordsOf = (value: unknown): string => {
    if (typeof value === 'string') return value.trim();
    return typeof value === 'number' ? String(value) : '';
};

const known = (names: Record<string, string>, value: unknown) => names[wordsOf(value)] ?? wordsOf(value);

/** "22/12/2026 14:00". Days and times come as the person's own; only a moment in UTC is converted. */
export function dayAndTime(value: unknown): string {
    const words = wordsOf(value);
    const parts = /^(\d{4})-(\d\d)-(\d\d)(?:[T ](\d\d:\d\d))?/.exec(words);
    if (!parts) return words;
    if (/(?:Z|[+-]\d\d:?\d\d)$/.test(words) && parts[4]) {
        const moment = new Date(words);
        const day = moment.toLocaleDateString('pt-BR', { timeZone: 'America/Sao_Paulo' });
        const time = moment.toLocaleTimeString('pt-BR', {
            timeZone: 'America/Sao_Paulo',
            hour: '2-digit',
            minute: '2-digit',
        });
        return `${day} ${time}`;
    }
    const [, year, month, day, time] = parts;
    return `${day}/${month}/${year}${time ? ` ${time}` : ''}`;
}

/** 90 minutes read "1h30", 45 read "45 min". */
export function minutesWords(value: unknown): string {
    const minutes = Number(value);
    if (!Number.isFinite(minutes) || minutes <= 0) return '';
    if (minutes < 60) return `${minutes} min`;
    const rest = minutes % 60;
    return `${Math.floor(minutes / 60)}h${rest === 0 ? '' : String(rest).padStart(2, '0')}`;
}

/** "22/12/2026 14:00–15:00": the day once, then from when to when. */
function periodWords({ date, start_time: start, end_time: end, starts_at: from, ends_at: to }: Payload): string {
    if (from) return [dayAndTime(from), dayAndTime(to)].filter(Boolean).join(' – ');
    const times = [wordsOf(start), wordsOf(end)].filter(Boolean).join('–');
    return [dayAndTime(date), times].filter(Boolean).join(' ');
}

const contactHref = (id: unknown) => (id ? `/erp/crm/contacts/${wordsOf(id)}` : undefined);

const yesNo = (value: unknown) => (typeof value === 'boolean' ? (value ? text.action.yes : text.action.no) : '');

const BY_KIND: Record<string, (payload: Payload) => Fact[]> = {
    create_task: (p) => [
        { label: labels.dueOn, words: dayAndTime(p.due_on) },
        { label: labels.priority, words: known(text.action.priorities, p.priority) },
        { label: labels.description, words: wordsOf(p.description), long: true },
    ],
    create_appointment: (p) => [
        { label: labels.when, words: periodWords(p) },
        { label: labels.location, words: wordsOf(p.location) },
        { label: labels.area, words: known(text.action.areas, p.area) },
        { label: labels.contact, words: wordsOf(p.contact_name), href: contactHref(p.contact_id) },
        { label: labels.description, words: wordsOf(p.description) || wordsOf(p.notes), long: true },
    ],
    register_interaction: (p) => [
        { label: labels.when, words: dayAndTime(p.occurred_at) },
        { label: labels.direction, words: known(interactionDirections, p.direction) },
        { label: labels.summary, words: wordsOf(p.summary), long: true },
    ],
    log_time_entry: (p) => [
        { label: labels.date, words: dayAndTime(p.worked_on) },
        { label: labels.minutes, words: minutesWords(p.minutes) },
        { label: labels.billable, words: yesNo(p.billable) },
    ],
    save_vault_draft: (p) => [{ label: labels.kind, words: known(vaultPtBR.kindLabels, p.kind) }],
    propose_memory: (p) => [
        { label: labels.scope, words: known(text.action.scopes, p.scope) },
        { label: labels.content, words: wordsOf(p.content), long: true },
    ],
    importar_arquivo_externo: (p) => [
        { label: labels.kind, words: known(vaultPtBR.kindLabels, p.kind) },
        { label: labels.drive, words: wordsOf(p.drive_id), code: true },
        { label: labels.item, words: wordsOf(p.item_id), code: true },
    ],
};

/** The case or contact, unless the card around already names it. */
function linkedTo({ payload, legal_case_id: caseId }: AgentProposal, run: AgentRun): Fact[] {
    const onCase = payload.legal_case_id ?? caseId;
    const facts: Fact[] = [];
    if (onCase && onCase !== run.case?.id) {
        facts.push({
            label: labels.case,
            words: `#${wordsOf(onCase)}`,
            href: `/erp/juridico/cases/${wordsOf(onCase)}`,
        });
    }
    const { contact_id: contact } = payload;
    if (contact && !payload.contact_name && contact !== run.contact?.id) {
        facts.push({ label: labels.contact, words: `#${wordsOf(contact)}`, href: contactHref(contact) });
    }
    return facts;
}

const isRedacted = ({ payload }: AgentProposal) => 'redacted' in payload;

export function factsOf(proposal: AgentProposal, run: AgentRun): Fact[] {
    if (isRedacted(proposal)) return [];
    const own = BY_KIND[proposal.kind]?.(proposal.payload) ?? [];
    return [...own, ...linkedTo(proposal, run)].filter(({ words }) => words !== '');
}

/** The thing itself in few words; the server's own sentence when the data does not say. */
export function actionTitle({ kind, payload, title }: AgentProposal): string {
    if (kind === 'register_interaction' && payload.contact_name) {
        const channel = known(interactionKinds, payload.channel);
        return text.action.interaction(channel, wordsOf(payload.contact_name));
    }
    if (kind === 'log_time_entry') return wordsOf(payload.description) || title;
    return wordsOf(payload.title) || title;
}

/** The whole text of a draft, verbatim. */
export function draftOf({ kind, payload }: AgentProposal): string | null {
    return kind === 'save_vault_draft' && typeof payload.content === 'string' ? payload.content : null;
}
