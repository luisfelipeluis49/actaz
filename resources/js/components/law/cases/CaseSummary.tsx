import { caseInstanceLabels, casePhaseLabels, clientPoloLabels, formatIsoDateBR, labelFor } from '../../../i18n/cases';
import { formatCurrencyBRL } from '../../../i18n/pt-BR';
import { Detail, Section } from './DossierParts';

/** The case fields shown on the dossier (`Cases/Show`). */
export interface CaseView {
    id: number;
    case_type: string;
    title: string;
    status: string;
    case_number: string | null;
    court: string | null;
    court_unit: string | null;
    district: string | null;
    state: string | null;
    instance: string | null;
    phase: string | null;
    practice_area: string | null;
    client_polo: string | null;
    subject: string | null;
    opposing_party: string | null;
    cause_value_cents: number | null;
    opened_on: string | null;
    closed_on: string | null;
    description: string | null;
    outcome: string | null;
    outcome_at: string | null;
    outcome_amount: string | null;
    revision: number;
}

function CourtDetails({ legalCase: c }: { legalCase: CaseView }) {
    return (
        <>
            <Detail label="Tribunal">{c.court ?? '—'}</Detail>
            <Detail label="Vara / órgão julgador">{c.court_unit ?? '—'}</Detail>
            <Detail label="Comarca / foro">{[c.district, c.state].filter(Boolean).join(' / ') || '—'}</Detail>
            <Detail label="Instância">{labelFor(caseInstanceLabels, c.instance)}</Detail>
            <Detail label="Fase">{labelFor(casePhaseLabels, c.phase)}</Detail>
        </>
    );
}

function Description({ text }: { text: string }) {
    return (
        <div className="mt-4 border-t border-border pt-4">
            <h3 className="text-xs font-medium tracking-wider text-foreground-muted uppercase">
                Descrição / observações
            </h3>
            <p className="mt-1 text-sm whitespace-pre-line text-foreground">{text}</p>
        </div>
    );
}

interface Props {
    legalCase: CaseView;
    areaLabels: Record<string, string>;
    responsibleName: string | null;
}

/** "Resumo": court data (judicial) or subject, area, value, responsible and dates. */
export default function CaseSummary({ legalCase: c, areaLabels, responsibleName }: Props) {
    const judicial = c.case_type === 'judicial';
    return (
        <Section title="Resumo" id="case-summary">
            <dl className="grid gap-4 sm:grid-cols-2">
                {judicial ? <CourtDetails legalCase={c} /> : <Detail label="Assunto">{c.subject ?? '—'}</Detail>}
                <Detail label="Área de atuação">{labelFor(areaLabels, c.practice_area)}</Detail>
                <Detail label="Polo do cliente">
                    {c.client_polo ? labelFor(clientPoloLabels, c.client_polo) : 'Não informado'}
                </Detail>
                <Detail label={judicial ? 'Valor da causa' : 'Valor envolvido'}>
                    <span className="tabular-nums">
                        {c.cause_value_cents === null ? '—' : formatCurrencyBRL(c.cause_value_cents)}
                    </span>
                </Detail>
                <Detail label="Responsável">{responsibleName ?? '—'}</Detail>
                <Detail label="Abertura">{formatIsoDateBR(c.opened_on)}</Detail>
                <Detail label="Encerramento">{formatIsoDateBR(c.closed_on)}</Detail>
            </dl>
            {c.description && <Description text={c.description} />}
        </Section>
    );
}
