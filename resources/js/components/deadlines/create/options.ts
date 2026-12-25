/** Options and pure helpers of the "Novo prazo" form (Deadlines/Create). */

import { courtArticles } from '../courtArticles';
import { DOUBLING, UNITS } from '../DeadlineFields';

export interface CaseOption {
    id: number;
    title: string;
    case_number: string | null;
    court_ref: string | null;
    /** The area of the case is criminal: the form starts with that count. */
    criminal: boolean;
    /** The court has places with their own calendar, and nobody said which one the case is in. */
    asks_place: boolean;
}

export interface CourtOption {
    court_id: number;
    court_unit_id: number | null;
    code: string;
    label: string;
}

export type CreateData = {
    legal_case_id: string;
    title: string;
    kind: string;
    trigger_kind: string;
    trigger_date: string;
    length: string;
    unit: string;
    doubled_reason: string;
    substantive_nature: string;
    /** Criminal deadlines: the answer about CPP Art. 798-A (`RecessField`). */
    recess_rule: string;
    assignee_id: string;
    add_to_team: boolean;
    /** Where the case runs; asked once and kept on the case. */
    case_place: string;
    court_ref: string;
    soft_offset_days: string;
    alternate_trigger_kind: string;
    alternate_trigger_date: string;
    personal_intimation: boolean;
    /** Why it changes; only a correction has one. */
    reason: string;
};

/** The length a new form starts with. Criminal deadlines have no usual one: 15 days would be too late for most. */
const USUAL_LENGTH: Record<string, string> = { procedural: '15', criminal: '', substantive: '15' };

type CountData = Pick<CreateData, 'kind' | 'unit' | 'length' | 'doubled_reason' | 'recess_rule'>;

/** What stays and what goes when the kind of count changes. */
export function withKind<T extends CountData>(current: T, kind: string): T {
    if (kind === current.kind) return { ...current };
    const doubling = DOUBLING[kind] ?? [];
    return {
        ...current,
        kind,
        unit: UNITS[kind][0].value,
        length: current.length === USUAL_LENGTH[current.kind] ? USUAL_LENGTH[kind] : current.length,
        doubled_reason: doubling.some(({ value }) => value === current.doubled_reason) ? current.doubled_reason : '',
        recess_rule: kind === 'criminal' ? current.recess_rule : '',
    };
}

/** The case is the one the form was opened from, or none: a guess would put the deadline in the wrong case (#519). */
export function initialCreateData(caseId: number | null, criminal = false): CreateData {
    const kind = criminal ? 'criminal' : 'procedural';
    return {
        legal_case_id: caseId === null ? '' : String(caseId),
        title: '',
        kind,
        trigger_kind: 'availability',
        trigger_date: '',
        length: USUAL_LENGTH[kind],
        unit: UNITS[kind][0].value,
        doubled_reason: '',
        substantive_nature: 'judicial',
        recess_rule: '',
        assignee_id: '',
        add_to_team: false,
        case_place: '',
        court_ref: '',
        soft_offset_days: '2',
        alternate_trigger_kind: '',
        alternate_trigger_date: '',
        personal_intimation: false,
        reason: '',
    };
}

export const TRIGGERS = [
    { value: 'availability', label: 'Disponibilização no DJe/DJEN' },
    { value: 'publication', label: 'Publicação' },
    { value: 'intimation', label: 'Intimação (consulta eletrônica)' },
    {
        value: 'tacit_electronic',
        label: 'Intimação eletrônica tácita (envio + 10 dias)',
    },
    { value: 'electronic_citation_confirmed', label: 'Citação eletrônica confirmada (Art. 231, IX, CPC)' },
    { value: 'manual', label: 'Dia do começo informado manualmente' },
];

/** Only on a deadline counted back from a hearing; "Novo prazo" never offers it. */
export const BACKWARD_TRIGGER = { value: 'backward_from_event', label: 'Dia da audiência (contagem regressiva)' };

/** The portal intimation of the same act (#103, F3): only with a DJe/DJEN trigger; the earlier date wins. */
export const PORTAL_TRIGGERS = [
    { value: 'intimation', label: 'Consulta eletrônica' },
    { value: 'tacit_electronic', label: 'Tácita (envio + 10 dias)' },
    { value: 'electronic_citation_confirmed', label: 'Citação eletrônica confirmada' },
];
export const GAZETTE = ['availability', 'publication'];
export const PORTAL = ['intimation', 'tacit_electronic', 'electronic_citation_confirmed'];

/** The three kinds of deadline; the hint of the procedural one names the article of the chosen court (#429). */
export function kindOptions(court: string | null) {
    const article = courtArticles(court)?.businessDays.replace('Art.', 'art.');
    return [
        { value: 'procedural', label: 'Processual', hint: article ? `Dias úteis (${article}).` : 'Dias úteis.' },
        { value: 'criminal', label: 'Processual penal', hint: 'Dias corridos (art. 798 CPP).' },
        { value: 'substantive', label: 'Material', hint: 'Dias corridos, meses ou anos (art. 132 CC).' },
    ];
}

/** CNJ segment J = 1 (Supremo Tribunal Federal), from a `J.TR[/unit]` code. */
export const isStfCode = (code: string | null | undefined) => (code ?? '').split('/')[0].split('.')[0] === '1';

export const NATURES = [
    {
        value: 'judicial',
        label: 'Judicial (ajuizamento)',
        hint: 'Cumprido com o ajuizamento, como a decadência do mandado de segurança ou da ação rescisória. Prorroga-se se vencer em dia sem expediente forense (Art. 975 §1º CPC).',
    },
    {
        value: 'extrajudicial',
        label: 'Extrajudicial',
        hint: 'Cumprido fora do Judiciário. Só se prorroga por fim de semana ou feriado civil (Art. 132 §1º CC); dias sem expediente apenas forense não prorrogam.',
    },
];

const CRIMINAL_MANUAL = 'Citação, intimação, audiência ou ciência em outra forma (data informada)';
const ELECTRONIC_CITATION = 'electronic_citation_confirmed';

/** What criminal procedure doesn't have goes: nobody is cited electronically there (Lei 11.419/2006, art. 6º). */
function triggersOf(kind: string) {
    if (kind !== 'criminal') return TRIGGERS;
    return TRIGGERS.filter((t) => t.value !== ELECTRONIC_CITATION).map((t) =>
        t.value === 'manual' ? { ...t, label: CRIMINAL_MANUAL } : t,
    );
}

/** The day of the notice in another way, such as a citation confirmed in the Domicílio Judicial Eletrônico. */
const NOTICE_DAY = { value: 'manual', label: 'Citação ou ciência confirmada (no próprio dia)' };

/** The second dates a kind of deadline can have next to the gazette. */
export const portalTriggers = (kind: string) =>
    kind === 'criminal'
        ? [...PORTAL_TRIGGERS.filter(({ value }) => value !== ELECTRONIC_CITATION), NOTICE_DAY]
        : PORTAL_TRIGGERS;

/** The second date in the words of this kind. The day stays: without its kind the form asks what it was. */
function secondTrigger(kind: string, stored: string): string {
    if (kind === 'criminal' && stored === ELECTRONIC_CITATION) return NOTICE_DAY.value;
    return portalTriggers(kind).some(({ value }) => value === stored) ? stored : '';
}

/**
 * The form of `withKind`. A stored date means what its trigger says, so it never moves to another trigger by itself: the
 * gazette would add a day to it. Only the day of a confirmed citation is, in a criminal case, the day of the notice.
 */
export function withFormKind(current: CreateData, kind: string): CreateData {
    const counted = withKind(current, kind);
    const next = { ...counted, alternate_trigger_kind: secondTrigger(kind, counted.alternate_trigger_kind) };
    if (kind === 'criminal' && next.trigger_kind === ELECTRONIC_CITATION) return { ...next, trigger_kind: 'manual' };
    const known = ['', BACKWARD_TRIGGER.value, ...triggersOf(kind).map(({ value }) => value)];
    return known.includes(next.trigger_kind) ? next : { ...next, trigger_kind: '', trigger_date: '' };
}

/** What was said about one case says nothing about the next one: "no exception" may be wrong there (#519). */
export function withCase(current: CreateData, id: string): CreateData {
    const next = { ...current, legal_case_id: id, case_place: '', recess_rule: '' };
    if (current.legal_case_id === '' || current.legal_case_id === id) return next;
    return { ...next, court_ref: '', doubled_reason: '', personal_intimation: false };
}

/** H2 (#104): at the STF a private lawyer's deadline runs from the DJe; portal triggers only with the prerogative. */
export function triggerOptions(stf: boolean, personalIntimation: boolean, kind: string) {
    return triggersOf(kind)
        .filter((t) => !stf || personalIntimation || !PORTAL.includes(t.value))
        .map((t) =>
            stf && t.value === 'publication'
                ? { ...t, label: 'Publicação — "DJ do dia" (Res. STF 700/2020, art. 3º)' }
                : t,
        );
}

/** What the person can answer about where the case runs: the places of its court, or none of them. */
export function placeOptions(court: string, courts: CourtOption[]) {
    const places = courts.filter(({ code }) => code.startsWith(`${court}/`));
    return [
        ...places.map(({ code, label }) => ({ value: code, label })),
        { value: court, label: 'Outro lugar, fora desta lista' },
    ];
}

const LIST = new Intl.ListFormat('pt-BR', { type: 'conjunction' });

/** What the engine still needs before it can count, or `null` when nothing is missing. */
export function missingForPreview(data: CreateData): string | null {
    const missing = [
        data.legal_case_id === '' && 'o processo',
        data.trigger_kind === '' && 'o marco inicial',
        data.trigger_date === '' && 'a data do marco inicial',
        data.length === '' && 'a duração',
        data.unit === '' && 'a unidade',
    ].filter((name) => name !== false);
    return missing.length > 0 ? `Informe ${LIST.format(missing)}.` : null;
}

const PREVIEW_KEYS = [
    'legal_case_id',
    'kind',
    'trigger_kind',
    'trigger_date',
    'length',
    'unit',
    'doubled_reason',
    'recess_rule',
    'court_ref',
    'case_place',
    'soft_offset_days',
] as const;

/** The `/prazos/calculo` URL for the live preview of the form, with the deadline that is being corrected, if any. */
export function createPreviewUrl(data: CreateData, offersPortal: boolean, deadlineId?: number): string {
    const params = new URLSearchParams();
    for (const key of PREVIEW_KEYS) {
        if (data[key] !== '') {
            params.set(key, data[key]);
        }
    }
    if (data.kind === 'substantive') {
        params.set('substantive_nature', data.substantive_nature);
    }
    if (offersPortal && data.alternate_trigger_kind !== '' && data.alternate_trigger_date !== '') {
        params.set('alternate_trigger_kind', data.alternate_trigger_kind);
        params.set('alternate_trigger_date', data.alternate_trigger_date);
    }
    if (deadlineId !== undefined) {
        params.set('deadline_id', String(deadlineId));
    }
    if (data.personal_intimation) {
        params.set('personal_intimation', '1');
    }
    return `/erp/juridico/prazos/calculo?${params.toString()}`;
}

/** The JSON body posted to `/erp/juridico/prazos`. */
export function createPayload(values: CreateData, offersPortal: boolean, stf: boolean) {
    return {
        ...values,
        legal_case_id: values.legal_case_id === '' ? null : Number(values.legal_case_id),
        length: Number(values.length),
        soft_offset_days: Number(values.soft_offset_days),
        assignee_id: values.assignee_id === '' ? null : Number(values.assignee_id),
        doubled_reason: values.doubled_reason === '' ? null : values.doubled_reason,
        substantive_nature: values.kind === 'substantive' ? values.substantive_nature : null,
        recess_rule: values.kind === 'criminal' && values.recess_rule !== '' ? values.recess_rule : null,
        case_place: values.case_place === '' ? null : values.case_place,
        court_ref: values.court_ref.trim() === '' ? null : values.court_ref.trim(),
        alternate_trigger_kind:
            offersPortal && values.alternate_trigger_kind !== '' ? values.alternate_trigger_kind : null,
        alternate_trigger_date:
            offersPortal && values.alternate_trigger_date !== '' ? values.alternate_trigger_date : null,
        personal_intimation: stf ? values.personal_intimation : null,
    };
}
