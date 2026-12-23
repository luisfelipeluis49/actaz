import { invoicingText as text } from '../../../i18n/invoicing';
import type { NfseDocumentSummary } from './invoicing-types';

const t = text.nfse;

export type NoteAction = 'reload' | 'query' | 'sync' | 'retryCancel' | 'discard' | 'conflict' | 'close' | 'issueDate';

export type NoteDetails = { label: string; title: string; texts: (string | null)[] };

export type Note = { line: string; tone?: string; actions?: NoteAction[]; details?: NoteDetails };

export type NoteContext = { enabled: boolean; environment: string; canManage: boolean; isAdmin: boolean };

const WARNING = 'text-warning-emphasis';

export const isConflict = (doc: NfseDocumentSummary | undefined) =>
    doc?.status === 'incerta' && doc.rejection_code === 'CONFLITO_NOTA';

/** The test mode of some cities only checks a request and keeps nothing, so a lookup can find nothing. */
export const isTestWithoutRecord = (doc: NfseDocumentSummary) =>
    doc.status === 'nao_localizada' && doc.rejection_code === 'TESTE_SEM_REGISTRO';

/** ActaZ must not issue another note for this invoice: one may exist, or its substitute is valid. */
export const forbidsNewNote = (doc: NfseDocumentSummary) =>
    doc.environment === 'producao' && (doc.status === 'encerrada_sem_nota' || doc.replaced);

/** A short line for the table cell; the long explanation opens in a dialog. */
function explained(line: string, title: string, texts: (string | null)[], actions?: NoteAction[]): Note {
    return { line, tone: WARNING, actions, details: { label: t.details, title, texts } };
}

function preparedNote(doc: NfseDocumentSummary, { enabled, environment }: NoteContext): Note {
    if (!doc.is_stale) return { line: t.inFlight, actions: ['reload'] };
    const resume = doc.environment === environment ? t.interruptedResume : t.interrupted;
    return { line: enabled ? resume : t.interruptedDisabled, tone: WARNING, actions: ['discard'] };
}

function sendingNote(doc: NfseDocumentSummary): Note {
    if (!doc.is_stale) return { line: t.inFlight, actions: ['reload'] };
    return { line: t.unknownResult, tone: WARNING, actions: ['query'] };
}

/** The server refuses a lookup in the first two minutes: until then the page is only reloaded. */
function cancellingNote(doc: NfseDocumentSummary): Note {
    if (!doc.is_stale && !doc.rejection_message) return { line: t.cancelInFlight, actions: ['reload'] };
    const texts = doc.rejection_message ? [doc.rejection_message, doc.rejection_guidance] : [t.cancelPendingExplain];
    const actions: NoteAction[] = doc.is_stale ? ['query', 'retryCancel'] : ['reload'];
    return explained(t.cancelStuckLine, t.cancelPendingTitle, texts, actions);
}

function rejectedNote(doc: NfseDocumentSummary): Note {
    const guidance = doc.rejection_guidance ? `${t.rejectionFix}: ${doc.rejection_guidance}` : null;
    const title = t.rejectedLine(doc.rejection_code);
    return {
        line: title,
        tone: 'text-danger-emphasis',
        details: { label: t.rejectionDetails, title, texts: [doc.rejection_message, guidance] },
    };
}

function uncertainNote(doc: NfseDocumentSummary, { isAdmin }: NoteContext): Note {
    const texts = [doc.rejection_message, doc.rejection_guidance];
    if (isConflict(doc)) {
        const line = isAdmin ? t.conflictLine : t.conflictAskAdmin;
        return explained(line, t.conflictTitle, texts, ['query', 'conflict']);
    }
    if (doc.nothing_sent) return explained(t.nothingSentLine, t.nothingSentTitle, texts, ['query', 'close']);
    const known = [doc.rejection_message ?? t.uncertainExplain, doc.rejection_guidance];
    return explained(t.uncertainLine, t.uncertainTitle, known, ['query']);
}

function notFoundNote(doc: NfseDocumentSummary, { isAdmin }: NoteContext): Note {
    const texts = [doc.rejection_message ?? t.notFoundExplain, doc.rejection_guidance];
    if (isTestWithoutRecord(doc)) return explained(t.testKeepsNothingLine, t.testKeepsNothing, texts, ['close']);
    if (doc.nothing_sent) return explained(t.notFoundNothingSent, t.nothingSentTitle, texts, ['query', 'close']);
    const closable = doc.not_found_confirmed || doc.environment === 'homologacao';
    if (closable) return explained(t.notFoundLine, t.notFoundTitle, texts, ['query', 'close']);
    return explained(t.notFoundLine, t.notFoundTitle, [...texts, isAdmin ? t.closeNeedsLookup : null], ['query']);
}

function closedNote(doc: NfseDocumentSummary): Note {
    return { line: forbidsNewNote(doc) ? t.closedForGoodLine : t.closedLine };
}

function cancelledNote(doc: NfseDocumentSummary): Note | undefined {
    if (!doc.replaced) return undefined;
    return explained(t.replacedLine, t.replacedTitle, [doc.rejection_message, doc.rejection_guidance]);
}

const NOTES: Record<string, (doc: NfseDocumentSummary, context: NoteContext) => Note | undefined> = {
    preparada: preparedNote,
    enviando: sendingNote,
    rejeitada: rejectedNote,
    incerta: uncertainNote,
    encerrada_conflito: (doc) => ({
        line: t.closedConflictLine,
        details: { label: t.details, title: t.statuses.encerrada_conflito, texts: [doc.rejection_guidance] },
    }),
    encerrada_sem_nota: closedNote,
    descartada: () => ({ line: t.discardedLine }),
    cancelando: cancellingNote,
    cancelada: cancelledNote,
    nao_localizada: notFoundNote,
    validada_teste: (doc) => ({
        line: t.validatedLine,
        details: { label: t.details, title: t.validatedOnlyTitle, texts: [doc.rejection_message] },
    }),
};

/** What the cell says about a note: an invoice left behind by an authorized note comes first. */
export function noteFor(doc: NfseDocumentSummary, context: NoteContext): Note | undefined {
    /* No issue date can be read from the XML: the invoice cannot be repaired from it. */
    if (doc.invoice_out_of_sync && doc.rejection_code === 'DATA_EMISSAO_AUSENTE') {
        const texts = [doc.rejection_message, doc.rejection_guidance];
        return explained(t.issueDateMissingLine, t.outOfSyncLine, texts, ['issueDate']);
    }
    if (doc.invoice_out_of_sync && context.canManage) {
        return { line: t.outOfSyncLine, tone: WARNING, actions: ['sync'] };
    }
    return NOTES[doc.status]?.(doc, context);
}

const FOR_ADMINISTRATORS: NoteAction[] = ['conflict', 'close', 'issueDate'];
/** These two name only the invoice, so beside a production note they would act on that one. */
const WITHOUT_DOCUMENT: NoteAction[] = ['conflict', 'retryCancel'];

/** The actions this person may take; closing is the administrator's, whether or not they manage finance. */
export function allowedActions(note: Note, { canManage, isAdmin }: NoteContext, besideProduction: boolean) {
    return (note.actions ?? []).filter((action) => {
        if (besideProduction && WITHOUT_DOCUMENT.includes(action)) return false;
        if (action === 'reload') return true;
        return FOR_ADMINISTRATORS.includes(action) ? isAdmin : canManage;
    });
}
