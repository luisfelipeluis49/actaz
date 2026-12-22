import { formatTimestampBR } from '../../../i18n/cases';
import { reviewStatusLabels } from '../../../i18n/deadlineWorkflow';
import { Lively } from '../../motion';
import { Badge, type BadgeTone, buttonClasses } from '../../ui';
import type { ProofRow } from './types';

const REVIEW_TONE: Record<string, BadgeTone> = { approved: 'success', returned: 'warning' };

function formatBytes(size: number): string {
    if (size < 1024 * 1024) {
        return `${Math.max(1, Math.round(size / 1024))} KB`;
    }
    return `${(size / (1024 * 1024)).toFixed(1).replace('.', ',')} MB`;
}

export function ProofDownload({ proof }: { proof: ProofRow }) {
    const kind = proof.mime === 'application/pdf' ? 'PDF' : 'imagem';
    return (
        <a href={proof.download_url} className={buttonClasses('secondary', 'sm')}>
            Baixar <span className="sr-only">comprovante {proof.protocol_number} </span>
            <span className="text-foreground-muted">
                {kind}, {formatBytes(proof.size)}
            </span>
        </a>
    );
}

function ReviewLine({ proof }: { proof: ProofRow }) {
    if (!proof.review_status) return null;
    return (
        <p className="mt-1.5 text-xs leading-relaxed text-foreground-muted">
            {reviewStatusLabels[proof.review_status]}
            {proof.reviewed_by_name && ` por ${proof.reviewed_by_name}`}
            {proof.reviewed_at && ` em ${formatTimestampBR(proof.reviewed_at)}`}
            {proof.return_reason && (
                <>
                    . <span className="text-foreground">Motivo: {proof.return_reason}</span>
                </>
            )}
        </p>
    );
}

function Proof({ proof }: { proof: ProofRow }) {
    const { review_status: status } = proof;
    return (
        <li className="flex list-none flex-wrap items-start justify-between gap-x-4 gap-y-3 py-3.5">
            <div className="min-w-0 flex-1 basis-64">
                <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm font-semibold [overflow-wrap:anywhere]">
                    Protocolo {proof.protocol_number}
                    <Badge tone={status ? REVIEW_TONE[status] : 'neutral'}>
                        {status ? reviewStatusLabels[status] : 'Aguardando conferência'}
                    </Badge>
                    {proof.after_fatal_deadline && <Badge tone="warning">Após o prazo fatal</Badge>}
                </p>
                <p className="mt-0.5 text-[0.8125rem] text-foreground-muted tabular-nums">
                    {formatTimestampBR(proof.filed_at)}
                    {proof.uploaded_by_name && `, registrado por ${proof.uploaded_by_name}`}
                </p>
                <ReviewLine proof={proof} />
            </div>
            <ProofDownload proof={proof} />
        </li>
    );
}

/** Protocols on record, the newest first. */
export function ProofList({ proofs }: { proofs: ProofRow[] }) {
    if (proofs.length === 0) {
        return <p className="text-sm text-foreground-muted">Nenhum protocolo registrado.</p>;
    }
    return (
        <Lively className="relative -my-3.5 divide-y divide-border">
            {proofs.map((proof) => (
                <Proof key={proof.id} proof={proof} />
            ))}
        </Lively>
    );
}
