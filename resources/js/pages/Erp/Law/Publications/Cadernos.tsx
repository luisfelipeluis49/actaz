import { Head } from '@inertiajs/react';

import { formatPlainDateBR } from '../../../../components/deadlines/CalculationTrail';
import { BackLink, EmptyState } from '../../../../components/deadlines/surface';
import {
    Badge,
    type BadgeTone,
    cn,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../../../components/ui';
import { formatDateBR } from '../../../../i18n/pt-BR';
import ErpLayout from '../../../../layouts/ErpLayout';

interface CadernoRun {
    id: number;
    tribunal: string;
    caderno_date: string;
    caderno_version: number | null;
    status: 'ok' | 'empty' | 'hash_mismatch' | 'failed';
    items_scanned: number;
    items_matched: number;
    matched_by_cnj: number;
    matched_by_oab: number;
    items_already_imported: number;
    items_missed: number;
    bytes: number;
    duration_ms: number;
    hash_ok: boolean | null;
    error: string | null;
    started_at: string;
}

const STATUS: Record<CadernoRun['status'], { label: string; tone: BadgeTone }> = {
    ok: { label: 'Concluída', tone: 'success' },
    empty: { label: 'Sem comunicações', tone: 'neutral' },
    hash_mismatch: { label: 'Hash divergente', tone: 'danger' },
    failed: { label: 'Falhou', tone: 'danger' },
};

const number = new Intl.NumberFormat('pt-BR');

function megabytes(bytes: number): string {
    return `${new Intl.NumberFormat('pt-BR', { maximumFractionDigits: 1 }).format(bytes / (1024 * 1024))} MB`;
}

const COLUMNS: [string, boolean][] = [
    ['Caderno', false],
    ['Situação', false],
    ['Lidas', true],
    ['Do escritório (CNJ / OAB)', true],
    ['Já importadas', true],
    ['Perdidas', true],
    ['Arquivo', false],
];

function RunRow({ run }: { run: CadernoRun }) {
    return (
        <TableRow>
            <TableCell>
                <p className="font-medium">{run.tribunal}</p>
                <p className="text-xs text-foreground-muted">
                    {formatPlainDateBR(run.caderno_date)}
                    {run.caderno_version !== null && ` · versão ${run.caderno_version}`}
                </p>
            </TableCell>
            <TableCell>
                <Badge tone={STATUS[run.status].tone}>{STATUS[run.status].label}</Badge>
                {run.error && <p className="mt-1 text-xs text-danger">{run.error}</p>}
                <p className="mt-1 text-xs text-foreground-muted">{formatDateBR(run.started_at)}</p>
            </TableCell>
            <TableCell className="text-right tabular-nums">{number.format(run.items_scanned)}</TableCell>
            <TableCell className="text-right tabular-nums">
                {number.format(run.items_matched)} ({run.matched_by_cnj} / {run.matched_by_oab})
            </TableCell>
            <TableCell className="text-right tabular-nums">{number.format(run.items_already_imported)}</TableCell>
            <TableCell
                className={cn(
                    'text-right font-semibold tabular-nums',
                    run.items_missed > 0 ? 'text-danger' : 'text-foreground',
                )}
            >
                {number.format(run.items_missed)}
            </TableCell>
            <TableCell className="text-xs text-foreground-muted">
                {megabytes(run.bytes)} · {number.format(Math.round(run.duration_ms / 1000))} s
                <br />
                SHA-256: {run.hash_ok === null ? '—' : run.hash_ok ? 'conferido' : 'divergente'}
            </TableCell>
        </TableRow>
    );
}

function RunsTable({ runs }: { runs: CadernoRun[] }) {
    return (
        <Table caption="Execuções da reconciliação, da mais recente para a mais antiga" captionHidden>
            <TableHead>
                <tr>
                    {COLUMNS.map(([column, numeric]) => (
                        <TableHeaderCell key={column} className={numeric ? 'text-right' : undefined}>
                            {column}
                        </TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {runs.map((run) => (
                    <RunRow key={run.id} run={run} />
                ))}
            </TableBody>
        </Table>
    );
}

export default function Cadernos({ firm, runs }: { firm: { id: number; name: string }; runs: CadernoRun[] }) {
    return (
        <ErpLayout firmName={firm.name} title="Reconciliação dos cadernos do DJEN">
            <Head title="Reconciliação dos cadernos — ActaZ" />
            <BackLink href="/erp/juridico/publicacoes">← Voltar para Publicações</BackLink>
            <p className="mb-6 max-w-3xl text-sm text-foreground-muted">
                Todo dia útil, o caderno do DJEN de cada tribunal com processos ativos do escritório é baixado, tem o
                SHA-256 conferido e é lido em fluxo. Guardamos apenas as comunicações dos processos e das inscrições na
                OAB do escritório; as demais são descartadas na leitura. &quot;Perdidas&quot; são as que as consultas
                diárias não tinham trazido e foram importadas agora.
            </p>

            {runs.length === 0 ? (
                <EmptyState>Nenhuma reconciliação executada ainda.</EmptyState>
            ) : (
                <RunsTable runs={runs} />
            )}
        </ErpLayout>
    );
}
