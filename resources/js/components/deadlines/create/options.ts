/** Options and pure helpers of the "Novo prazo" form (Deadlines/Create). */

import { courtArticles } from '../courtArticles';

export interface CaseOption {
    id: number;
    title: string;
    case_number: string | null;
    court_ref: string | null;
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
    assignee_id: string;
    add_to_team: boolean;
    court_ref: string;
    soft_offset_days: string;
    alternate_trigger_kind: string;
    alternate_trigger_date: string;
    personal_intimation: boolean;
    /** Why it changes; only a correction has one. */
    reason: string;
};

/** The case is the one the form was opened from, or none: a guess would put the deadline in the wrong case (#519). */
export function initialCreateData(caseId: number | null): CreateData {
    return {
        legal_case_id: caseId === null ? '' : String(caseId),
        title: '',
        kind: 'procedural',
        trigger_kind: 'availability',
        trigger_date: '',
        length: '15',
        unit: 'business_days',
        doubled_reason: '',
        substantive_nature: 'judicial',
        assignee_id: '',
        add_to_team: false,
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

/**
 * Common substantive deadlines (#103, I3): both are filed in court, so they take the judicial nature (extended to
 * the next day with court business, Art. 975 §1º CPC); the calculation still shows the original date.
 */
export const PRESETS = [
    {
        value: 'mandado_de_seguranca',
        label: 'Mandado de segurança, 120 dias',
        title: 'Impetração de mandado de segurança (Lei 12.016/2009, Art. 23)',
        length: '120',
        unit: 'days',
    },
    {
        value: 'acao_rescisoria',
        label: 'Ação rescisória, 2 anos',
        title: 'Ajuizamento de ação rescisória (Art. 975 CPC)',
        length: '2',
        unit: 'years',
    },
];

/** The two kinds of deadline; the hint of the procedural one names the article of the chosen court (#429). */
export function kindOptions(court: string | null) {
    const article = courtArticles(court)?.businessDays.replace('Art.', 'art.');
    return [
        { value: 'procedural', label: 'Processual', hint: article ? `Dias úteis (${article}).` : 'Dias úteis.' },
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

/** H2 (#104): at the STF a private lawyer's deadline runs from the DJe; portal triggers only with the prerogative. */
export function triggerOptions(stf: boolean, personalIntimation: boolean) {
    return TRIGGERS.filter((t) => !stf || personalIntimation || !PORTAL.includes(t.value)).map((t) =>
        stf && t.value === 'publication' ? { ...t, label: 'Publicação — "DJ do dia" (Res. STF 700/2020, art. 3º)' } : t,
    );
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
    'court_ref',
    'soft_offset_days',
] as const;

/** The `/prazos/calculo` URL for the live preview of the current form data. */
export function createPreviewUrl(data: CreateData, offersPortal: boolean): string {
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
        court_ref: values.court_ref.trim() === '' ? null : values.court_ref.trim(),
        alternate_trigger_kind:
            offersPortal && values.alternate_trigger_kind !== '' ? values.alternate_trigger_kind : null,
        alternate_trigger_date:
            offersPortal && values.alternate_trigger_date !== '' ? values.alternate_trigger_date : null,
        personal_intimation: stf ? values.personal_intimation : null,
    };
}
