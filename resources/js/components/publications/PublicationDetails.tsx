import { formatDateBR } from '../../i18n/pt-BR';
import {
    labelFor,
    matchReasonLabels,
    mediumLabels,
    publicationStatusLabels,
    sourceLabels,
} from '../../i18n/publications';
import { formatPlainDateBR } from '../deadlines/CalculationTrail';
import { Detail, linkClass, SectionCard } from '../deadlines/surface';

export interface PublicationView {
    id: number;
    source: string;
    source_id: string;
    source_url: string | null;
    tribunal: string;
    court_unit: string | null;
    case_number: string | null;
    court_ref: string | null;
    communication_type: string | null;
    document_type: string | null;
    procedural_class: string | null;
    medium: string | null;
    availability_date: string;
    publication_date: string | null;
    publication_rule_version: string | null;
    status: string;
    match_reason: string | null;
    dismissed_reason: string | null;
    cancelled: boolean;
    cancelled_on: string | null;
    cancellation_reason: string | null;
    first_seen_at: string;
    last_seen_at: string;
    revisions: number;
    text: string;
    lawyers: { name: string; oab: string | null }[];
}

export interface CaseSummary {
    id: number;
    title: string;
    case_number: string | null;
    /** The area of the case is criminal: its deadlines start with that count. */
    criminal: boolean;
}

function SourceDetails({ publication }: { publication: PublicationView }) {
    return (
        <>
            <Detail term="Situação">
                {labelFor(publicationStatusLabels, publication.status)}
                {publication.match_reason && ` · ${labelFor(matchReasonLabels, publication.match_reason)}`}
            </Detail>
            <Detail term="Fonte">
                {labelFor(sourceLabels, publication.source)} · id {publication.source_id}
            </Detail>
            <Detail term="Capturada em">{formatDateBR(publication.first_seen_at)}</Detail>
            <Detail term="Última verificação">
                {formatDateBR(publication.last_seen_at)}
                {publication.revisions > 0 && ` · ${publication.revisions} versão(ões) anterior(es) guardada(s)`}
            </Detail>
        </>
    );
}

function CommunicationDetails({ publication }: { publication: PublicationView }) {
    return (
        <dl className="grid gap-4 sm:grid-cols-2">
            <Detail term="Disponibilização">{formatPlainDateBR(publication.availability_date)}</Detail>
            <Detail term="Publicação (calculada)">
                {publication.publication_date
                    ? `${formatPlainDateBR(publication.publication_date)} — Art. 224, §2º, CPC`
                    : '—'}
            </Detail>
            <Detail term="Tribunal">
                {publication.tribunal}
                {publication.court_ref && ` (J.TR ${publication.court_ref})`}
            </Detail>
            <Detail term="Órgão">{publication.court_unit ?? '—'}</Detail>
            <Detail term="Processo (CNJ)">
                <span className="font-mono">{publication.case_number ?? '—'}</span>
            </Detail>
            <Detail term="Tipo">
                {[publication.communication_type, publication.document_type].filter(Boolean).join(' — ') || '—'}
            </Detail>
            <Detail term="Classe">{publication.procedural_class ?? '—'}</Detail>
            <Detail term="Meio">{labelFor(mediumLabels, publication.medium)}</Detail>
            <SourceDetails publication={publication} />
        </dl>
    );
}

export function DetailsCard({ publication }: { publication: PublicationView }) {
    return (
        <SectionCard id="details-title" title="Dados da comunicação">
            <CommunicationDetails publication={publication} />
            {publication.source_url && (
                <p className="mt-4 text-sm">
                    <a href={publication.source_url} target="_blank" rel="noopener noreferrer" className={linkClass}>
                        Abrir no sistema do tribunal (nova aba)
                    </a>
                </p>
            )}
        </SectionCard>
    );
}

/** The publication text ("Teor"): legal text, so always a solid, readable surface. */
export function TextCard({ publication }: { publication: PublicationView }) {
    return (
        <SectionCard id="text-title" title="Teor">
            <div className="max-h-[32rem] overflow-y-auto text-sm leading-relaxed whitespace-pre-wrap text-foreground">
                {publication.text || '—'}
            </div>
            {publication.lawyers.length > 0 && (
                <div className="mt-4 border-t border-border pt-4">
                    <h3 className="text-sm font-medium text-foreground">Advogados destinatários</h3>
                    <ul className="mt-2 space-y-1 text-sm text-foreground">
                        {publication.lawyers.map((lawyer, index) => (
                            <li key={index}>
                                {lawyer.name}
                                {lawyer.oab && <span className="text-foreground-muted"> — {lawyer.oab}</span>}
                            </li>
                        ))}
                    </ul>
                </div>
            )}
        </SectionCard>
    );
}
