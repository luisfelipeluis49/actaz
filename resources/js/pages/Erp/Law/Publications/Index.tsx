import { Head, Link } from '@inertiajs/react';
import { formatPlainDateBR } from '../../../../components/deadlines/CalculationTrail';
import Pagination, { type PaginatorLink } from '../../../../components/erp/Pagination';
import {
    labelFor,
    matchReasonLabels,
    publicationFilterLabels,
    publicationStatusLabels,
} from '../../../../i18n/publications';
import StaleTribunals, { type StaleTribunal } from '../../../../components/publications/StaleTribunals';
import { FlashStatus, linkClass } from '../../../../components/deadlines/surface';
import {
    Badge,
    buttonClasses,
    cn,
    EmptyState,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../../../components/ui';
import ErpLayout from '../../../../layouts/ErpLayout';

interface PublicationRow {
    id: number;
    tribunal: string;
    court_unit: string | null;
    case_number: string | null;
    communication_type: string | null;
    availability_date: string;
    publication_date: string | null;
    status: string;
    match_reason: string | null;
    legal_case_id: number | null;
    case_title: string | null;
    suggested_user_name: string | null;
    cancelled: boolean;
    is_new: boolean;
}

interface Props {
    firm: { id: number; name: string };
    publications: {
        data: PublicationRow[];
        links: PaginatorLink[];
        total: number;
    };
    filters: { status: string };
    counts: { key: string; count: number }[];
    stale_tribunals: StaleTribunal[];
    can_audit: boolean;
}

const COLUMNS = ['Disponibilização', 'Publicação', 'Tribunal / órgão', 'Processo', 'Tipo', 'Situação'];

function FilterPills({ counts, current }: { counts: Props['counts']; current: string }) {
    return (
        <nav aria-label="Filtros de publicações" className="flex flex-wrap gap-2">
            {counts.map(({ key, count }) => {
                const active = current === key;
                return (
                    <Link
                        key={key}
                        href={`/erp/juridico/publicacoes?status=${key}`}
                        aria-current={active ? 'page' : undefined}
                        className={cn(
                            'ax-focus-ring rounded-pill border px-3 py-1 text-sm',
                            active
                                ? 'border-primary bg-primary text-primary-foreground'
                                : 'border-border-strong bg-surface text-foreground hover:bg-surface-subtle',
                        )}
                    >
                        {labelFor(publicationFilterLabels, key)} <span aria-hidden="true">·</span> {count}
                    </Link>
                );
            })}
        </nav>
    );
}

function CaseCell({ row }: { row: PublicationRow }) {
    return (
        <TableCell>
            {row.legal_case_id && row.case_title ? (
                <Link href={`/erp/juridico/cases/${row.legal_case_id}`} className={linkClass}>
                    {row.case_title}
                </Link>
            ) : (
                <span className="text-foreground-muted">Não vinculada</span>
            )}
            {row.case_number && (
                <span className="block font-mono text-xs text-foreground-muted">{row.case_number}</span>
            )}
            {!row.legal_case_id && row.suggested_user_name && (
                <span className="block text-xs text-foreground-muted">Advogado(a): {row.suggested_user_name}</span>
            )}
        </TableCell>
    );
}

function StatusCell({ row }: { row: PublicationRow }) {
    return (
        <TableCell>
            <span className="block">{labelFor(publicationStatusLabels, row.status)}</span>
            {row.match_reason && (
                <span className="block text-xs text-foreground-muted">
                    {labelFor(matchReasonLabels, row.match_reason)}
                </span>
            )}
            {row.cancelled && (
                <Badge tone="danger" className="mt-1">
                    Cancelada na fonte
                </Badge>
            )}
        </TableCell>
    );
}

function PublicationRowView({ row }: { row: PublicationRow }) {
    return (
        <TableRow className={row.is_new ? 'bg-info-subtle hover:bg-info-subtle!' : undefined}>
            <TableCell className="whitespace-nowrap tabular-nums">
                <Link href={`/erp/juridico/publicacoes/${row.id}`} className={linkClass}>
                    {formatPlainDateBR(row.availability_date)}
                </Link>
                {row.is_new && (
                    <Badge tone="info" className="ml-2">
                        Nova
                    </Badge>
                )}
            </TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">
                {row.publication_date ? formatPlainDateBR(row.publication_date) : '—'}
            </TableCell>
            <TableCell>
                <span className="font-medium">{row.tribunal}</span>
                {row.court_unit && <span className="block text-foreground-muted">{row.court_unit}</span>}
            </TableCell>
            <CaseCell row={row} />
            <TableCell>{row.communication_type ?? '—'}</TableCell>
            <StatusCell row={row} />
        </TableRow>
    );
}

function PublicationsTable({ publications, status }: { publications: Props['publications']; status: string }) {
    if (publications.data.length === 0) return <EmptyState title="Nenhuma publicação neste filtro." />;
    return (
        <Table
            caption={`Publicações — ${labelFor(publicationFilterLabels, status)} (${publications.total})`}
            captionHidden
        >
            <TableHead>
                <tr>
                    {COLUMNS.map((column) => (
                        <TableHeaderCell key={column}>{column}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {publications.data.map((row) => (
                    <PublicationRowView key={row.id} row={row} />
                ))}
            </TableBody>
        </Table>
    );
}

function HeaderActions({ canAudit }: { canAudit: boolean }) {
    return (
        <>
            {canAudit && (
                <Link href="/erp/juridico/reconciliacao-cadernos" className={buttonClasses('secondary')}>
                    Auditoria da reconciliação dos cadernos do DJEN
                </Link>
            )}
            <Link
                href="/erp/juridico/publicacoes/monitoramento-nomes"
                className={buttonClasses('secondary')}
                data-watchlist-link
            >
                Monitoramento por nome e termos
            </Link>
        </>
    );
}

export default function PublicationsIndex({ firm, publications, filters, counts, stale_tribunals, can_audit }: Props) {
    return (
        <ErpLayout
            firmName={firm.name}
            title="Publicações"
            description="Intimações capturadas do DJEN para os processos do escritório e para as inscrições na OAB dos seus advogados. Guardamos apenas o que corresponde ao escritório. A data de publicação é calculada pelo motor de prazos (Art. 224, §2º, CPC)."
            actions={<HeaderActions canAudit={can_audit} />}
        >
            <Head title="Publicações — ActaZ" />
            <div className="space-y-6">
                <FlashStatus className="" />
                <StaleTribunals tribunals={stale_tribunals} />
                <FilterPills counts={counts} current={filters.status} />
                <PublicationsTable publications={publications} status={filters.status} />
                <Pagination links={publications.links} />
            </div>
        </ErpLayout>
    );
}
