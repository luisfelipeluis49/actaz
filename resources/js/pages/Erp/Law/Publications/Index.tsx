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
    Table,
    TableBody,
    TableCell,
    TableEmpty,
    TableHead,
    TableHeaderCell,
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
        <nav aria-label="Filtros de publicações" className="mb-4 flex flex-wrap gap-2">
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
        <tr className={row.is_new ? 'bg-info-subtle' : 'bg-surface hover:bg-surface-subtle'}>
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
        </tr>
    );
}

function PublicationsTable({ publications, status }: { publications: Props['publications']; status: string }) {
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
                {publications.data.length === 0 && (
                    <TableEmpty colSpan={COLUMNS.length}>Nenhuma publicação neste filtro.</TableEmpty>
                )}
                {publications.data.map((row) => (
                    <PublicationRowView key={row.id} row={row} />
                ))}
            </TableBody>
        </Table>
    );
}

export default function PublicationsIndex({ firm, publications, filters, counts, stale_tribunals, can_audit }: Props) {
    return (
        <ErpLayout firmName={firm.name} title="Publicações">
            <Head title="Publicações — ActaZ" />
            <FlashStatus />

            <StaleTribunals tribunals={stale_tribunals} className="mb-6" />
            <nav aria-label="Ferramentas de publicações" className="mb-4 flex flex-wrap gap-2">
                {can_audit && (
                    <Link href="/erp/juridico/reconciliacao-cadernos" className={buttonClasses('secondary', 'sm')}>
                        Auditoria da reconciliação dos cadernos do DJEN
                    </Link>
                )}
                <Link
                    href="/erp/juridico/publicacoes/monitoramento-nomes"
                    className={buttonClasses('secondary', 'sm')}
                    data-watchlist-link
                >
                    Monitoramento por nome e termos
                </Link>
            </nav>

            <p className="mb-4 max-w-3xl text-sm text-foreground-muted">
                Intimações capturadas do DJEN para os processos do escritório e para as inscrições na OAB dos seus
                advogados. Guardamos apenas o que corresponde ao escritório. A data de publicação é calculada pelo motor
                de prazos (Art. 224, §2º, CPC).
            </p>

            <FilterPills counts={counts} current={filters.status} />
            <PublicationsTable publications={publications} status={filters.status} />

            <div className="mt-4">
                <Pagination links={publications.links} />
            </div>
        </ErpLayout>
    );
}
