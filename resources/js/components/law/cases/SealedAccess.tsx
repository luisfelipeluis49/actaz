import { Form, router } from '@inertiajs/react';

import {
    Button,
    FormField,
    Select,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '@/components/ui';

import { formatTimestampBR } from '../../../i18n/cases';
import type { Confidentiality } from '../CaseConfidentialityPanel';
import { sectionLabelClass } from './SecrecyLifting';

/** Where a sealed case was opened (`models::sealed_case_view::SURFACE_*`). */
const VIEW_SURFACES: Record<string, string> = {
    dossier: 'Dossiê',
    case_edit: 'Edição do processo',
    deadline: 'Prazo',
    filing_proof: 'Comprovante de protocolo',
    publication: 'Publicação',
    publication_review: 'Revisão de publicação',
};

/** Strict secrecy toggle (#99): only the allow-list and the firm admins keep seeing the case. */
export function StrictSealBox({
    caseId,
    strictSeal,
    canManage,
}: {
    caseId: number;
    strictSeal: boolean;
    canManage: boolean;
}) {
    const toggle = () =>
        router.put(`/erp/juridico/cases/${caseId}/sigilo-estrito`, { strict: !strictSeal }, { preserveScroll: true });
    return (
        <div className="mt-3 rounded-control border border-border bg-warning-subtle p-3">
            <p id="case-strict-seal-hint" className="text-xs text-warning-emphasis">
                Com o sigilo estrito, os sócios que não estão na lista deixam de ver o processo, seus prazos,
                publicações, audiências e credenciais; os administradores continuam vendo. Para ativá-lo, você precisa
                estar na lista de membros autorizados.
            </p>
            {canManage ? (
                <Button
                    variant="secondary"
                    size="sm"
                    className="mt-2"
                    aria-describedby="case-strict-seal-hint"
                    aria-pressed={strictSeal}
                    onClick={toggle}
                >
                    {strictSeal ? 'Desativar sigilo estrito' : 'Ativar sigilo estrito'}
                </Button>
            ) : (
                <p className="mt-2 text-xs font-medium text-warning-emphasis">
                    Autorize-se na lista abaixo para poder ativar o sigilo estrito.
                </p>
            )}
        </div>
    );
}

type Members = Confidentiality['members'];

/** The sealed case's allow-list (Art. 189 §1 CPC). The last member cannot be removed. */
export function MemberList({ caseId, members, canManage }: { caseId: number; members: Members; canManage: boolean }) {
    const remove = (userId: number) =>
        router.delete(`/erp/juridico/cases/${caseId}/membros/${userId}`, { preserveScroll: true });
    return (
        <ul className="mt-3 divide-y divide-border">
            {members.map((member) => (
                <li key={member.user_id} className="flex items-center justify-between gap-2 py-2 text-sm">
                    <span>
                        <span className="font-medium text-foreground">{member.name}</span>
                        <span className="block text-xs text-foreground-muted">
                            Desde {formatTimestampBR(member.added_at)}
                        </span>
                    </span>
                    {canManage && members.length > 1 && (
                        <Button
                            variant="secondary"
                            size="sm"
                            onClick={() => remove(member.user_id)}
                            aria-label={`Remover acesso de ${member.name}`}
                        >
                            Remover
                        </Button>
                    )}
                </li>
            ))}
        </ul>
    );
}

export function AddMemberForm({ caseId, candidates }: { caseId: number; candidates: Confidentiality['candidates'] }) {
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/membros`}
            method="post"
            options={{ preserveScroll: true }}
            className="mt-3 flex flex-wrap items-end gap-2"
        >
            {({ errors, processing }) => (
                <>
                    <FormField
                        id="case-member-user_id"
                        label="Autorizar membro"
                        error={errors.user_id}
                        className="grow"
                    >
                        <Select
                            name="user_id"
                            options={candidates.map((person) => ({ value: String(person.id), label: person.name }))}
                        />
                    </FormField>
                    <Button type="submit" size="sm" disabled={processing}>
                        Autorizar
                    </Button>
                </>
            )}
        </Form>
    );
}

/** Who opened the sealed case, where and when (#99). */
export function AccessLog({ views }: { views: Confidentiality['views'] }) {
    return (
        <>
            <h3 className={`mt-6 ${sectionLabelClass}`}>Registro de acessos</h3>
            {views.length === 0 ? (
                <p className="mt-2 text-sm text-foreground-muted">Nenhum acesso registrado.</p>
            ) : (
                <Table caption="Últimos acessos a este processo sigiloso" captionHidden wrapperClassName="mt-2">
                    <TableHead>
                        <tr>
                            <TableHeaderCell>Quem</TableHeaderCell>
                            <TableHeaderCell>Onde</TableHeaderCell>
                            <TableHeaderCell>Quando</TableHeaderCell>
                        </tr>
                    </TableHead>
                    <TableBody>
                        {views.map((view, index) => (
                            <TableRow key={`${view.viewed_at}-${index}`}>
                                <TableCell>{view.user_name ?? '—'}</TableCell>
                                <TableCell className="text-foreground-muted">
                                    {VIEW_SURFACES[view.surface] ?? view.surface}
                                </TableCell>
                                <TableCell className="text-foreground-muted tabular-nums">
                                    {formatTimestampBR(view.viewed_at)}
                                </TableCell>
                            </TableRow>
                        ))}
                    </TableBody>
                </Table>
            )}
        </>
    );
}
