import { Head, router } from '@inertiajs/react';

import { PageFlash } from '../../../components/adm/AdmUi';
import { useGuardedVisit } from '../../../components/adm/useGuardedVisit';
import {
    Badge,
    type BadgeTone,
    Button,
    EmptyState,
    Section,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../../components/ui';
import { formatTimestampBR } from '../../../i18n/cases';
import { accessActionWords, accessResourceWords, codeWords } from '../../../i18n/codes';
import { securityText } from '../../../i18n/security';
import ErpLayout from '../../../layouts/ErpLayout';

interface BreakGlassRow {
    id: number;
    legal_case_id: number;
    requester_name: string;
    justification: string;
    status: string;
    decided_by_name: string | null;
    expires_at: string | null;
    is_expired: boolean;
    revision: number;
    created_at: string;
    can_decide: boolean;
}

interface ConfidentialAccessRow {
    id: number;
    resource_type: string;
    resource_id: number;
    legal_case_id: number | null;
    user_name: string | null;
    action: string;
    purpose: string | null;
    accessed_at: string;
}

interface Props {
    requests: BreakGlassRow[];
    access_logs: ConfidentialAccessRow[];
    can_view_logs: boolean;
}

const STATUS: Record<string, { label: string; tone: BadgeTone }> = {
    pending: { label: 'Pendente', tone: 'warning' },
    approved: { label: 'Aprovado', tone: 'success' },
    rejected: { label: 'Recusado', tone: 'neutral' },
    revoked: { label: 'Revogado', tone: 'neutral' },
    expired: { label: 'Expirado', tone: 'neutral' },
};

function RequestActions({ request: r }: { request: BreakGlassRow }) {
    const { submitting, run } = useGuardedVisit();
    const send = (action: 'aprovar' | 'recusar' | 'revogar') => () =>
        run((done) =>
            router.post(`/adm/acesso-emergencial/${r.id}/${action}`, { expected_revision: r.revision }, done),
        );
    return (
        <div className="flex flex-wrap gap-2">
            {r.status === 'pending' && r.can_decide && (
                <>
                    <Button size="sm" aria-disabled={submitting} onClick={send('aprovar')}>
                        Aprovar (24h)
                    </Button>
                    <Button variant="danger" size="sm" aria-disabled={submitting} onClick={send('recusar')}>
                        Recusar
                    </Button>
                </>
            )}
            {r.status === 'approved' && !r.is_expired && r.can_decide && (
                <Button variant="secondary" size="sm" aria-disabled={submitting} onClick={send('revogar')}>
                    Revogar
                </Button>
            )}
        </div>
    );
}

function RequestRow({ request: r }: { request: BreakGlassRow }) {
    const status = STATUS[r.status] ?? { label: r.status, tone: 'neutral' };
    return (
        <TableRow>
            <TableCell className="tabular-nums">#{r.legal_case_id}</TableCell>
            <TableCell>{r.requester_name}</TableCell>
            <TableCell className="min-w-56">{r.justification}</TableCell>
            <TableCell>
                <Badge tone={status.tone}>{status.label}</Badge>
            </TableCell>
            <TableCell>
                <RequestActions request={r} />
            </TableCell>
        </TableRow>
    );
}

function RequestsTable({ requests }: { requests: BreakGlassRow[] }) {
    if (requests.length === 0) return <EmptyState title="Nenhuma solicitação de acesso emergencial." />;
    return (
        <Table caption="Solicitações de acesso emergencial" captionHidden>
            <TableHead>
                <tr>
                    {['Processo', 'Solicitante', 'Justificativa', 'Status', 'Ações'].map((h) => (
                        <TableHeaderCell key={h}>{h}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {requests.map((r) => (
                    <RequestRow key={r.id} request={r} />
                ))}
            </TableBody>
        </Table>
    );
}

function AccessLogTable({ logs }: { logs: ConfidentialAccessRow[] }) {
    if (logs.length === 0) return <EmptyState title="Nenhum acesso a itens confidenciais registrado." />;
    return (
        <Table caption="Registro de acessos a itens confidenciais" captionHidden>
            <TableHead>
                <tr>
                    {['Usuário', 'Recurso', 'Ação', 'Data/Hora'].map((h) => (
                        <TableHeaderCell key={h}>{h}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {logs.map((l) => (
                    <TableRow key={l.id}>
                        <TableCell>{l.user_name ?? 'Usuário removido'}</TableCell>
                        <TableCell>
                            {codeWords(accessResourceWords, l.resource_type)} #{l.resource_id}
                        </TableCell>
                        <TableCell>{codeWords(accessActionWords, l.action, 'Outra ação')}</TableCell>
                        <TableCell className="tabular-nums">{formatTimestampBR(l.accessed_at)}</TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

export default function BreakGlass({ requests, access_logs, can_view_logs }: Props) {
    return (
        <ErpLayout
            title={securityText.breakGlassTitle}
            description="Disponível apenas para processos confidenciais (nunca para segredo de justiça). Expiração padrão em 24 horas."
        >
            <Head title={securityText.breakGlassTitle} />
            <div className="space-y-6">
                <PageFlash className="" />
                <Section variant="plain" title="Solicitações de acesso emergencial">
                    <RequestsTable requests={requests} />
                </Section>
                {can_view_logs && (
                    <Section variant="plain" title="Registro de acessos a itens confidenciais">
                        <AccessLogTable logs={access_logs} />
                    </Section>
                )}
            </div>
        </ErpLayout>
    );
}
