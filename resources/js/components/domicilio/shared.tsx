import { Link } from '@inertiajs/react';

import { formatIsoDateBR } from '../../i18n/cases';
import { FlashStatus, linkClass } from '../deadlines/surface';
import { Table, TableBody, TableCell, TableHead, TableHeaderCell } from '../ui';

/** One Domicílio communication as listed (metadata only: no content, no links). */
export interface CommunicationRow {
    id: number;
    client_id: number;
    client_name: string;
    legal_case_id: number | null;
    case_title: string | null;
    case_number: string;
    communication_type: string;
    type_label: string;
    court_name: string | null;
    court_unit: string | null;
    sent_on: string;
    ciencia_due_on: string | null;
    portal_status: string;
    outcome: string;
    alert_kind: string | null;
    suggested_task_due_on: string | null;
    task_id: number | null;
    deadline_id: number | null;
    fatal_deadline: string | null;
    opened_at: string | null;
}

export const PORTAL_STATUS: Record<string, string> = {
    EM_CURSO: 'Aguardando ciência',
    INTEIRO_TEOR_OBTIDO: 'Teor obtido',
    CIENTE: 'Ciência registrada',
    CIENCIA_AUTOMATICA: 'Ciência automática (tácita)',
    CANCELADA: 'Cancelada pelo tribunal',
};

export const OUTCOME: Record<string, string> = {
    pending: 'Em acompanhamento',
    deadline_created: 'Prazo criado',
    citation_not_confirmed: 'Citação não confirmada',
    cancelled: 'Cancelada',
    deadline_failed: 'Prazo não calculado',
};

export const ALERT: Record<string, string> = {
    citation_not_confirmed:
        'Citação não confirmada em 3 dias úteis: risco de multa de até 5% do valor da causa (art. 246, § 1º-C, CPC). Documente a justa causa.',
    needs_case: 'Ciência ocorrida, mas a comunicação não está vinculada a um processo: vincule para criar o prazo.',
    deadline_failed: 'Ciência ocorrida, mas o prazo não pôde ser calculado: crie-o manualmente.',
};

export const NATURE: Record<string, string> = {
    private: 'Direito privado',
    public: 'Direito público',
};

export function label(map: Record<string, string>, value: string | null | undefined): string {
    if (!value) {
        return '—';
    }
    return map[value] ?? value;
}

/** The server's flash status (kept as `Toast` for the Domicílio pages). */
export function Toast() {
    return <FlashStatus />;
}

const COLUMNS = ['Enviada em', 'Tipo', 'Empresa', 'Processo', 'Situação no Domicílio', 'Acompanhamento', 'Prazo fatal'];

function CommunicationRowView({ row, showClient }: { row: CommunicationRow; showClient: boolean }) {
    return (
        <tr className={row.alert_kind ? 'bg-danger-subtle' : 'bg-surface hover:bg-surface-subtle'}>
            <TableCell className="whitespace-nowrap tabular-nums">{formatIsoDateBR(row.sent_on)}</TableCell>
            <TableCell>
                <Link href={`/erp/juridico/domicilio/comunicacoes/${row.id}`} className={linkClass}>
                    {row.type_label}
                </Link>
            </TableCell>
            {showClient && <TableCell>{row.client_name}</TableCell>}
            <TableCell>
                <span className="block tabular-nums">{row.case_number}</span>
                {row.case_title && <span className="block text-xs text-foreground-muted">{row.case_title}</span>}
            </TableCell>
            <TableCell>{label(PORTAL_STATUS, row.portal_status)}</TableCell>
            <TableCell>
                {label(OUTCOME, row.outcome)}
                {row.alert_kind && (
                    <span className="mt-1 block text-xs font-medium text-danger">
                        Alerta: {label(ALERT, row.alert_kind)}
                    </span>
                )}
            </TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">
                {row.fatal_deadline ? formatIsoDateBR(row.fatal_deadline) : '—'}
            </TableCell>
        </tr>
    );
}

/** Communications table: the caption names it for screen readers. */
export function CommunicationsTable({
    rows,
    caption,
    showClient,
}: {
    rows: CommunicationRow[];
    caption: string;
    showClient: boolean;
}) {
    if (rows.length === 0) {
        return <p className="text-sm text-foreground-muted">Nenhuma comunicação.</p>;
    }
    return (
        <Table caption={caption} captionHidden>
            <TableHead>
                <tr>
                    {COLUMNS.filter((column) => showClient || column !== 'Empresa').map((column) => (
                        <TableHeaderCell key={column}>{column}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {rows.map((row) => (
                    <CommunicationRowView key={row.id} row={row} showClient={showClient} />
                ))}
            </TableBody>
        </Table>
    );
}
