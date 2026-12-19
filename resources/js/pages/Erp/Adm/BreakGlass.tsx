import { Head, router } from '@inertiajs/react';

import { sectionTitle } from '../../../components/adm/AdmUi';
import { Button, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../../../components/ui';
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

function decide(id: number, revision: number, action: 'aprovar' | 'recusar') {
    router.post(`/adm/acesso-emergencial/${id}/${action}`, { expected_revision: revision });
}

function revoke(id: number, revision: number) {
    router.post(`/adm/acesso-emergencial/${id}/revogar`, { expected_revision: revision });
}

function RequestActions({ request: r }: { request: BreakGlassRow }) {
    return (
        <div className="flex flex-wrap gap-2">
            {r.status === 'pending' && r.can_decide && (
                <>
                    <Button size="sm" onClick={() => decide(r.id, r.revision, 'aprovar')}>
                        Aprovar (24h)
                    </Button>
                    <Button variant="danger" size="sm" onClick={() => decide(r.id, r.revision, 'recusar')}>
                        Recusar
                    </Button>
                </>
            )}
            {r.status === 'approved' && !r.is_expired && r.can_decide && (
                <Button variant="secondary" size="sm" onClick={() => revoke(r.id, r.revision)}>
                    Revogar
                </Button>
            )}
        </div>
    );
}

function RequestsSection({ requests }: { requests: BreakGlassRow[] }) {
    return (
        <section aria-labelledby="break-glass-requests">
            <h2 id="break-glass-requests" className={sectionTitle}>
                Solicitações de acesso emergencial
            </h2>
            <p className="mb-4 text-sm text-foreground-muted">
                Disponível apenas para processos confidenciais (nunca para segredo de justiça). Expiração padrão em 24
                horas.
            </p>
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
                        <TableRow key={r.id}>
                            <TableCell className="tabular-nums">#{r.legal_case_id}</TableCell>
                            <TableCell>{r.requester_name}</TableCell>
                            <TableCell className="min-w-56">{r.justification}</TableCell>
                            <TableCell>{r.status}</TableCell>
                            <TableCell>
                                <RequestActions request={r} />
                            </TableCell>
                        </TableRow>
                    ))}
                </TableBody>
            </Table>
        </section>
    );
}

function AccessLogSection({ logs }: { logs: ConfidentialAccessRow[] }) {
    return (
        <section aria-labelledby="break-glass-logs">
            <h2 id="break-glass-logs" className={sectionTitle}>
                Registro de acessos a itens confidenciais
            </h2>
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
                                {l.resource_type} #{l.resource_id}
                            </TableCell>
                            <TableCell>{l.action}</TableCell>
                            <TableCell className="tabular-nums">{l.accessed_at}</TableCell>
                        </TableRow>
                    ))}
                </TableBody>
            </Table>
        </section>
    );
}

export default function BreakGlass({ requests, access_logs, can_view_logs }: Props) {
    return (
        <ErpLayout title={securityText.breakGlassTitle}>
            <Head title={securityText.breakGlassTitle} />
            <div className="space-y-8">
                <RequestsSection requests={requests} />
                {can_view_logs && <AccessLogSection logs={access_logs} />}
            </div>
        </ErpLayout>
    );
}
