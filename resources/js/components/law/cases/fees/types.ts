/** Fee agreements, events, reciprocal loser-pays and "destaque" requests on `Cases/Fees` (#43, #134). */
export type Agreement = {
    id: number;
    version: number;
    fee_kind: string;
    amount_cents: string | null;
    success_bps: number | null;
    minimum_cents: string | null;
    contract_reference: string | null;
    contract_reference_date: string | null;
    contract_filed_on: string | null;
    has_retention_clause: boolean;
    effective_on: string;
    /** On top of the monthly or fixed fee before it, or in its place; `null` when nobody was asked. */
    adds_to_previous: boolean | null;
    /** The versions that a person ticked as replaced; `null` when all before it are meant, or none. */
    replaced_versions: number[] | null;
    supersedes_id: number | null;
};

/** A fee that no later version replaced. A new version can take its place. */
export type StandingFee = {
    /** Its newest version, by which the form names it. */
    id: number;
    /** More than one when a fixed fee was agreed on top of another. */
    versions: number[];
    fee_kind: string;
    amount_cents: string | null;
    success_bps: number | null;
    /** Who agreed it, when that is not the client of the case now. */
    client: string | null;
};

export type FeeTitle = {
    id: number;
    finance_title_id: number;
    owner_kind: string;
    category_code: string;
    amount_cents: string;
    status: string;
    paid_cents: string;
    supersedes_id: number | null;
    is_current: boolean;
};

export type FeeEventRecord = {
    id: number;
    event_kind: string;
    amount_cents: string;
    stage: string;
    recognition_on: string;
    case_reference: string;
    receivable_title_id: number | null;
    settlement_id: number | null;
    /** "Mês 01/2027", "Parcela 1 de 2" or "Valor à parte". */
    fee_target: string | null;
    titles: FeeTitle[];
};

export type FeeEvent = {
    event: FeeEventRecord;
    history: {
        id: number;
        from_stage: string | null;
        to_stage: string;
        transitioned_on: string;
        evidence_reference: string | null;
    }[];
};

export type Reciprocal = {
    id: number;
    event_id: number;
    amount_cents: string;
    recorded_on: string;
    client_name: string;
    case_reference: string;
};

export type Destaque = {
    id: number;
    agreement_id: number;
    event_id: number | null;
    status: string;
    lifting_reference: string;
    ended_mandate_confirmed: boolean;
    ended_mandate: boolean;
    issuance_already_recorded: boolean;
    issuance_already_recorded_confirmed: boolean;
};

export type Member = { id: number; name: string; vinculo: string };

export const kinds: Record<string, string> = {
    contratual_fixo: 'Contratual fixo',
    contratual_mensal: 'Contratual mensal',
    exito: 'Êxito',
    hora: 'Por hora',
};

export const stages: Record<string, string> = {
    previsao_condicional: 'Previsão condicional',
    a_receber: 'A receber',
    receita_realizada: 'Receita realizada',
    cancelado: 'Cancelado',
};

/** `yyyy-MM-dd…` → `dd/MM/yyyy`. */
export const datePt = (date: string) => {
    const [y, m, d] = date.slice(0, 10).split('-');
    return `${d}/${m}/${y}`;
};
