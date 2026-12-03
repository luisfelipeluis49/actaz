export type CalendarScope = 'national' | 'segment' | 'tribunal' | 'unit';
export type AppliesTo = 'all' | 'electronic' | 'physical';
export type EntryType =
    | 'holiday'
    | 'no_court_business'
    | 'recess'
    | 'deadline_suspension'
    | 'partial_hours'
    | 'system_unavailability';
export type EntryStatus = 'suggested' | 'active' | 'revoked' | 'rejected';

export interface CourtOption {
    court_id: number;
    court_unit_id: number | null;
    code: string;
    label: string;
    segment: number;
}

export interface CalendarEntryRow {
    id: number;
    entry_key: string;
    revision: number;
    is_global: boolean;
    scope: CalendarScope;
    scope_label: string;
    segment: number | null;
    court_id: number | null;
    court_unit_id: number | null;
    applies_to: AppliesTo;
    entry_type: EntryType;
    starts_on: string;
    ends_on: string;
    starts_time: string | null;
    ends_time: string | null;
    title: string;
    legal_basis: string;
    source_url: string | null;
    status: EntryStatus;
    change_reason: string | null;
    import_source: string | null;
    outage_daytime_minutes: number | null;
    outage_late_night: boolean | null;
    outage_extension_granted: boolean | null;
    /** Holidays only: also a state or municipal civil holiday (Código Civil, Art. 132, § 1º). */
    civil_holiday: boolean;
}

/** Res. CNJ 185/2013 Art. 11 ("ou"; #98): a court act, more than 60 minutes between 6h and 23h, or any outage 23h–24h. */
export function outageQualifies(minutes: number, lateNight: boolean, granted: boolean): boolean {
    return granted || minutes > 60 || lateNight;
}

/** pt-BR labels for the court calendar (#25). */
export const ENTRY_TYPE_LABEL: Record<EntryType, string> = {
    holiday: 'Feriado',
    no_court_business: 'Sem expediente forense',
    recess: 'Recesso forense',
    deadline_suspension: 'Suspensão de prazos',
    partial_hours: 'Expediente reduzido',
    system_unavailability: 'Indisponibilidade do sistema',
};

export const ENTRY_TYPE_HINT: Record<EntryType, string> = {
    holiday: 'O dia não é útil e não é contado (Art. 216 CPC).',
    no_court_business: 'Suspensão do expediente: o dia não é útil e não é contado (Art. 216 CPC).',
    recess: 'Recesso do tribunal: dias não úteis. A suspensão de 20/12 a 20/01 (Art. 220 CPC) já é aplicada automaticamente.',
    deadline_suspension: 'O fórum funciona, mas a contagem fica suspensa nesses dias.',
    partial_hours: 'Conta normalmente no curso do prazo; só adia o dia do começo ou do vencimento (Art. 224 §1º CPC).',
    system_unavailability:
        'Só prorroga se um ato do tribunal conceder, se passar de 60 min entre 6h e 23h ou se houver indisponibilidade entre 23h e 24h (Res. CNJ 185/2013, Art. 11). Só adia o dia do começo ou do vencimento (Art. 224 §1º CPC).',
};

export const SCOPE_LABEL: Record<CalendarScope, string> = {
    national: 'Nacional',
    segment: 'Segmento da Justiça (J)',
    tribunal: 'Tribunal',
    unit: 'Unidade (comarca, foro, vara)',
};

export const APPLIES_TO_LABEL: Record<AppliesTo, string> = {
    all: 'Todos os autos',
    electronic: 'Somente autos eletrônicos',
    physical: 'Somente autos físicos',
};

export const STATUS_LABEL: Record<EntryStatus, { label: string; badge: string }> = {
    suggested: { label: 'Sugestão', badge: 'bg-sky-100 text-sky-900' },
    active: { label: 'Vigente', badge: 'bg-emerald-100 text-emerald-900' },
    revoked: {
        label: 'Revogada',
        badge: 'bg-slate-200 text-slate-700 line-through',
    },
    rejected: { label: 'Rejeitada', badge: 'bg-slate-200 text-slate-700' },
};

export function formatPeriod(entry: Pick<CalendarEntryRow, 'starts_on' | 'ends_on' | 'starts_time' | 'ends_time'>) {
    const br = (iso: string) => {
        const [y, m, d] = iso.split('-');
        return `${d}/${m}/${y}`;
    };
    const range =
        entry.starts_on === entry.ends_on ? br(entry.starts_on) : `${br(entry.starts_on)} a ${br(entry.ends_on)}`;
    const times = [entry.starts_time && `das ${entry.starts_time}`, entry.ends_time && `até ${entry.ends_time}`]
        .filter(Boolean)
        .join(' ');
    return times ? `${range}, ${times}` : range;
}
