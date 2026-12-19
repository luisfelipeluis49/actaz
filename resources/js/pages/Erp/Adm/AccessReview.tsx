import { Form, Head, Link, usePage } from '@inertiajs/react';

import { KpiCard, Notice, sectionTitle } from '../../../components/adm/AdmUi';
import {
    Badge,
    Button,
    buttonClasses,
    Card,
    CardContent,
    CardDescription,
    CardHeader,
    CardTitle,
    FormField,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
    Textarea,
} from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

interface AccessReviewMemberRow {
    membership_id: number;
    user_id: number;
    name: string;
    email: string;
    status: string;
    profile_name: string;
    profile_label: string;
    permissions: string[];
    last_accessed_at: string | null;
    is_dormant: boolean;
    is_over_privileged: boolean;
    over_privileged_reasons: string[];
    sod_conflicts: string[];
}

interface AccessReviewHistoryRow {
    id: number;
    reviewed_by_name: string;
    reviewed_at: string;
    member_count: number;
    dormant_count: number;
    over_privileged_count: number;
    notes: string | null;
}

interface Report {
    members: AccessReviewMemberRow[];
    dormant_count: number;
    over_privileged_count: number;
    dormant_days_threshold: number;
}

interface Props {
    firm: { id: number; name: string };
    report: Report;
    reviews: AccessReviewHistoryRow[];
}

function formatDatePtBr(iso: string | null): string {
    if (!iso) return 'Nunca';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleString('pt-BR', { timeZone: 'America/Sao_Paulo' });
}

const STATUS_LABELS: Record<string, string> = {
    convidado: 'Convidado',
    ativo: 'Ativo',
    suspenso: 'Suspenso',
    removido: 'Removido',
};

function statusLabel(status: string): string {
    return STATUS_LABELS[status] ?? status;
}

function Summary({ report }: { report: Report }) {
    return (
        <div className="mb-6 grid gap-4 sm:grid-cols-3">
            <KpiCard label="Total de vínculos" value={report.members.length} />
            <KpiCard
                tone="warning"
                label={<>Dormentes (&ge; {report.dormant_days_threshold} dias)</>}
                value={report.dormant_count}
            />
            <KpiCard tone="danger" label="Privilégio elevado / Conflitos SoD" value={report.over_privileged_count} />
        </div>
    );
}

function Alerts({ member }: { member: AccessReviewMemberRow }) {
    return (
        <div className="flex flex-col items-start gap-1">
            {member.is_dormant && <Badge tone="warning">Dormente</Badge>}
            {member.is_over_privileged && <Badge tone="danger">Privilégio elevado</Badge>}
            {member.over_privileged_reasons.map((reason, idx) => (
                <span key={idx} className="text-xs text-foreground-muted">
                    {reason}
                </span>
            ))}
        </div>
    );
}

function MembersReport({ members }: { members: AccessReviewMemberRow[] }) {
    return (
        <Table caption="Vínculos revisados" captionHidden wrapperClassName="mb-8">
            <TableHead>
                <tr>
                    {['Membro', 'Status', 'Perfil', 'Último acesso', 'Alertas', 'Permissões'].map((h) => (
                        <TableHeaderCell key={h}>{h}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {members.map((m) => (
                    <TableRow key={m.membership_id}>
                        <TableCell>
                            <div className="font-medium">{m.name}</div>
                            <div className="text-xs text-foreground-muted">{m.email}</div>
                        </TableCell>
                        <TableCell className="text-foreground-muted">{statusLabel(m.status)}</TableCell>
                        <TableCell>{m.profile_label}</TableCell>
                        <TableCell className="text-foreground-muted tabular-nums">
                            {formatDatePtBr(m.last_accessed_at)}
                        </TableCell>
                        <TableCell>
                            <Alerts member={m} />
                        </TableCell>
                        <TableCell className="min-w-56 text-xs text-foreground-muted">
                            {m.permissions.length > 0 ? m.permissions.join(', ') : '—'}
                        </TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

function ConfirmReview() {
    return (
        <Card as="section" className="mb-8">
            <CardHeader>
                <CardTitle as="h2">Confirmar revisão de acessos</CardTitle>
                <CardDescription>
                    O registro de revisão é imutável (somente inclusão) e grava o responsável, a data e os totais
                    auditados.
                </CardDescription>
            </CardHeader>
            <CardContent>
                <Form method="post" action="/adm/users/revisao-acessos" className="grid gap-3 sm:max-w-xl">
                    {({ processing }) => (
                        <>
                            <FormField id="review-notes" label="Observações (opcional)">
                                <Textarea name="notes" rows={2} />
                            </FormField>
                            <div>
                                <Button type="submit" loading={processing}>
                                    Confirmar revisão
                                </Button>
                            </div>
                        </>
                    )}
                </Form>
            </CardContent>
        </Card>
    );
}

function HistoryRow({ review: r }: { review: AccessReviewHistoryRow }) {
    return (
        <TableRow>
            <TableCell className="text-foreground-muted tabular-nums">{formatDatePtBr(r.reviewed_at)}</TableCell>
            <TableCell className="font-medium">{r.reviewed_by_name}</TableCell>
            <TableCell className="tabular-nums">{r.member_count}</TableCell>
            <TableCell className="tabular-nums">{r.dormant_count}</TableCell>
            <TableCell className="tabular-nums">{r.over_privileged_count}</TableCell>
            <TableCell className="text-foreground-muted">{r.notes ?? '—'}</TableCell>
        </TableRow>
    );
}

function History({ reviews }: { reviews: AccessReviewHistoryRow[] }) {
    return (
        <section aria-labelledby="review-history-heading">
            <h2 id="review-history-heading" className={sectionTitle}>
                Histórico de revisões confirmadas
            </h2>
            <Table caption="Histórico de revisões confirmadas" captionHidden>
                <TableHead>
                    <tr>
                        {['Data', 'Responsável', 'Vínculos', 'Dormentes', 'Privilégio elevado', 'Observações'].map(
                            (h) => (
                                <TableHeaderCell key={h}>{h}</TableHeaderCell>
                            ),
                        )}
                    </tr>
                </TableHead>
                <TableBody>
                    {reviews.length === 0 && (
                        <tr>
                            <td colSpan={6} className="px-4 py-6 text-sm text-foreground-muted">
                                Nenhuma revisão confirmada até o momento.
                            </td>
                        </tr>
                    )}
                    {reviews.map((r) => (
                        <HistoryRow key={r.id} review={r} />
                    ))}
                </TableBody>
            </Table>
        </section>
    );
}

export default function AccessReview({ firm, report, reviews }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;
    return (
        <ErpLayout firmName={firm.name} title="Revisão de Acessos">
            <Head title="Revisão de Acessos — ActaZ" />
            <div className="mb-6 flex flex-wrap items-center justify-between gap-3">
                <Link href="/adm/users" className={buttonClasses('secondary', 'sm')}>
                    Voltar para Equipe
                </Link>
                <a href="/adm/users/revisao-acessos.csv" className={buttonClasses('primary')}>
                    Exportar CSV
                </a>
            </div>
            {toast && (
                <Notice tone="success" role="status" className="mb-4">
                    {toast}
                </Notice>
            )}
            <Summary report={report} />
            <MembersReport members={report.members} />
            <ConfirmReview />
            <History reviews={reviews} />
        </ErpLayout>
    );
}
