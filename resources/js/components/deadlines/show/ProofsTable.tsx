import { formatTimestampBR } from '../../../i18n/cases';
import { reviewStatusLabels } from '../../../i18n/deadlineWorkflow';
import { Badge, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../../ui';
import { linkClass } from '../surface';

export interface ProofRow {
    id: number;
    protocol_number: string;
    filed_at: string;
    size: number;
    mime: string;
    sha256: string;
    review_status: 'approved' | 'returned' | null;
    reviewed_at: string | null;
    return_reason: string | null;
    uploaded_by_name: string | null;
    reviewed_by_name: string | null;
    download_url: string;
    after_fatal_deadline: boolean;
}

const COLUMNS = ['Protocolo', 'Data e hora', 'Registrado por', 'Conferência', 'Arquivo'];

function formatBytes(size: number): string {
    if (size < 1024 * 1024) {
        return `${Math.max(1, Math.round(size / 1024))} KB`;
    }
    return `${(size / (1024 * 1024)).toFixed(1).replace('.', ',')} MB`;
}

function ReviewCell({ proof }: { proof: ProofRow }) {
    if (!proof.review_status) {
        return <>Aguardando</>;
    }
    return (
        <>
            <p>
                {reviewStatusLabels[proof.review_status]}
                {proof.reviewed_by_name && ` por ${proof.reviewed_by_name}`}
                {proof.reviewed_at && ` em ${formatTimestampBR(proof.reviewed_at)}`}
            </p>
            {proof.return_reason && <p className="text-xs text-foreground-muted">Motivo: {proof.return_reason}</p>}
        </>
    );
}

function ProofRowView({ proof }: { proof: ProofRow }) {
    return (
        <TableRow>
            <TableCell className="font-medium">{proof.protocol_number}</TableCell>
            <TableCell className="tabular-nums">
                {formatTimestampBR(proof.filed_at)}
                {proof.after_fatal_deadline && (
                    <Badge tone="warning" className="ml-2">
                        Após o prazo fatal
                    </Badge>
                )}
            </TableCell>
            <TableCell>{proof.uploaded_by_name ?? '—'}</TableCell>
            <TableCell>
                <ReviewCell proof={proof} />
            </TableCell>
            <TableCell>
                <a href={proof.download_url} className={linkClass}>
                    Baixar ({proof.mime === 'application/pdf' ? 'PDF' : 'imagem'}, {formatBytes(proof.size)})
                </a>
            </TableCell>
        </TableRow>
    );
}

export function ProofsTable({ proofs }: { proofs: ProofRow[] }) {
    if (proofs.length === 0) {
        return <p className="text-sm text-foreground-muted">Nenhum protocolo registrado.</p>;
    }
    return (
        <Table caption="Protocolos registrados, do mais recente ao mais antigo" captionHidden>
            <TableHead>
                <tr>
                    {COLUMNS.map((column) => (
                        <TableHeaderCell key={column}>{column}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {proofs.map((proof) => (
                    <ProofRowView key={proof.id} proof={proof} />
                ))}
            </TableBody>
        </Table>
    );
}
