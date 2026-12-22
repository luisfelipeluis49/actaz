/** What the screen behind the assistant is about: it gives the composer its context and suggestions. */
import { assistantText as text } from '../../i18n/assistente';
import type { ScreenHint } from './state';
import type { AskContext, LinkedCase, LinkedContact } from './types';

export type Screen = {
    /** The address without its query: another key is another screen. */
    key: string;
    case: LinkedCase | null;
    contact: LinkedContact | null;
    suggestions: readonly string[];
};

/** What the pages that show a case or a contact send. */
export type ScreenProps = {
    legal_case?: { id?: unknown; title?: string | null; case_number?: string | null; is_sealed?: boolean } | null;
    confidentiality?: { is_sealed?: boolean; strict_seal?: boolean } | null;
    contact?: { id?: unknown; name?: string | null } | null;
};

export const ASSISTANT_HREF = '/erp/juridico/agentes';

const CASE_PATH = /^\/erp\/juridico\/(?:processos|cases)\/(\d+)(?:\/|$)/;
const CONTACT_PATH = /^\/erp\/crm\/contacts\/(\d+)(?:\/|$)/;

/** The Assistente pages: the list, a conversation and its audit. */
const OWN_PATH = /^\/erp\/juridico\/agentes(?:\/|$)/;

const SUGGESTIONS: [path: RegExp, kind: keyof typeof text.suggestions][] = [
    [CASE_PATH, 'case'],
    [CONTACT_PATH, 'contact'],
    [/^\/erp\/juridico\/(?:publicacoes|domicilio|reconciliacao-cadernos)(?:\/|$)/, 'publications'],
    [/^\/erp\/(?:(?:juridico|crm|adm)\/agenda|juridico\/audiencias-pericias)(?:\/|$)/, 'agenda'],
    [/^\/erp\/(?:financeiro|adm\/financas|juridico\/faturamento)(?:\/|$)/, 'finance'],
];

export const isOwnPage = (path: string) => OWN_PATH.test(path);

function caseOn(path: string, { legal_case: record, confidentiality }: ScreenProps): LinkedCase | null {
    const id = Number(CASE_PATH.exec(path)?.[1]);
    if (!id) return null;
    const known = record && Number(record.id) === id ? record : null;
    const sealed = Boolean(known?.is_sealed || confidentiality?.is_sealed || confidentiality?.strict_seal);
    return { id, label: known?.case_number || known?.title || `#${id}`, is_sealed: sealed };
}

function contactOn(path: string, { contact: record }: ScreenProps): LinkedContact | null {
    const id = Number(CONTACT_PATH.exec(path)?.[1]);
    if (!id) return null;
    const known = record && Number(record.id) === id ? record : null;
    return { id, label: known?.name || `#${id}` };
}

function suggestionsOn(path: string): readonly string[] {
    const kind = SUGGESTIONS.find(([pattern]) => pattern.test(path))?.[1] ?? 'general';
    return text.suggestions[kind];
}

/** Reads the screen from its address and props; what the page says itself (`hint`) comes first. */
export function screenOf(path: string, props: ScreenProps, hint: ScreenHint | null): Screen {
    return {
        key: path,
        case: hint?.case === undefined ? caseOn(path, props) : hint.case,
        contact: hint?.contact === undefined ? contactOn(path, props) : hint.contact,
        suggestions: hint?.suggestions?.length ? hint.suggestions.slice(0, 3) : suggestionsOn(path),
    };
}

/** The server takes one of the two: a case already names its client. */
export function contextOf(screen: Pick<Screen, 'case' | 'contact'>): AskContext | null {
    if (screen.case) return { case: screen.case };
    return screen.contact ? { contact: screen.contact } : null;
}
