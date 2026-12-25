import { Form, router, useForm } from '@inertiajs/react';

import { Lively, Swap } from '@/components/motion';
import { Avatar, Badge, Button, FormField, Select, useConfirm } from '@/components/ui';

import { formatTimestampBR } from '../../../i18n/cases';
import type { Confidentiality } from '../CaseConfidentialityPanel';
import FormFromButton, { FormEnd } from './FormFromButton';
import PanelBlock from './PanelBlock';

const strictQuestion = (strictSeal: boolean) =>
    strictSeal
        ? {
              title: 'Desativar o sigilo estrito?',
              description: 'Os sócios com gestão de sigilo voltam a ver este processo.',
              confirmLabel: 'Desativar sigilo estrito',
          }
        : {
              title: 'Ativar o sigilo estrito?',
              description: 'Os sócios que não estão na lista deixam de ver este processo.',
              confirmLabel: 'Ativar sigilo estrito',
          };

function StrictToggle({ caseId, strictSeal }: { caseId: number; strictSeal: boolean }) {
    const confirm = useConfirm();
    const { transform, put, processing } = useForm({});
    const toggle = async () => {
        if (!(await confirm(strictQuestion(strictSeal)))) return;
        transform(() => ({ strict: !strictSeal }));
        put(`/erp/juridico/cases/${caseId}/sigilo-estrito`, { preserveScroll: true });
    };
    return (
        <Button
            variant="secondary"
            size="sm"
            aria-describedby="case-strict-seal-hint"
            loading={processing}
            onClick={toggle}
        >
            {strictSeal ? 'Desativar sigilo estrito' : 'Ativar sigilo estrito'}
        </Button>
    );
}

/** Strict secrecy (#99): only the allow-list and the firm admins keep seeing the case. */
export function StrictSeal({
    caseId,
    strictSeal,
    canManage,
}: {
    caseId: number;
    strictSeal: boolean;
    canManage: boolean;
}) {
    const state = (
        <Badge tone={strictSeal ? 'warning' : 'neutral'}>
            <Swap value={strictSeal}>{strictSeal ? 'Ativo' : 'Inativo'}</Swap>
        </Badge>
    );
    return (
        <PanelBlock
            title={<>Sigilo estrito {state}</>}
            end={canManage && <StrictToggle caseId={caseId} strictSeal={strictSeal} />}
        >
            <p id="case-strict-seal-hint" className="max-w-[75ch] text-sm leading-relaxed text-foreground-muted">
                Com o sigilo estrito, os sócios que não estão na lista deixam de ver o processo, seus prazos,
                publicações, audiências e credenciais; os administradores continuam vendo. Para ativá-lo, você precisa
                estar na lista de membros autorizados.
            </p>
            {!canManage && (
                <p className="mt-2 text-sm font-medium text-foreground">
                    Autorize-se na lista acima para poder ativar o sigilo estrito.
                </p>
            )}
        </PanelBlock>
    );
}

type Member = Confidentiality['members'][number];

function useRemoveMember(caseId: number, strictSeal: boolean) {
    const confirm = useConfirm();
    return async ({ user_id, name }: Member) => {
        const sure = await confirm({
            title: `Remover o acesso de ${name}?`,
            description: strictSeal
                ? 'Fora da lista, só os administradores continuam vendo este processo.'
                : 'Fora da lista, só os sócios com gestão de sigilo e os administradores continuam vendo este processo.',
            confirmLabel: 'Remover acesso',
            tone: 'danger',
        });
        if (sure) router.delete(`/erp/juridico/cases/${caseId}/membros/${user_id}`, { preserveScroll: true });
    };
}

function MemberList({ caseId, confidentiality: c }: { caseId: number; confidentiality: Confidentiality }) {
    const remove = useRemoveMember(caseId, c.strict_seal);
    const canRemove = c.can_manage_members && c.members.length > 1;
    return (
        <Lively aria-label="Membros autorizados" className="mb-3 divide-y divide-border">
            {c.members.map((member) => (
                <li key={member.user_id} className="flex items-center gap-3 py-2.5 text-sm">
                    <Avatar name={member.name} size="md" />
                    <div className="min-w-0 flex-1">
                        <p className="font-medium text-foreground">{member.name}</p>
                        <p className="text-xs text-foreground-muted tabular-nums">
                            Desde {formatTimestampBR(member.added_at)}
                        </p>
                    </div>
                    {canRemove && (
                        <Button
                            variant="ghost"
                            size="sm"
                            onClick={() => remove(member)}
                            aria-label={`Remover acesso de ${member.name}`}
                        >
                            Remover
                        </Button>
                    )}
                </li>
            ))}
        </Lively>
    );
}

function AddMember({
    caseId,
    candidates,
    onDone,
}: {
    caseId: number;
    candidates: Confidentiality['candidates'];
    onDone: () => void;
}) {
    const options = candidates.map(({ id, name }) => ({ value: String(id), label: name }));
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/membros`}
            method="post"
            options={{ preserveScroll: true }}
            onSuccess={onDone}
            className="space-y-4"
        >
            {({ errors, processing }) => (
                <>
                    <FormField id="case-member-user_id" label="Autorizar membro" error={errors.user_id}>
                        <Select name="user_id" placeholder="Selecione…" options={options} />
                    </FormField>
                    <FormEnd onCancel={onDone}>
                        <Button type="submit" size="sm" loading={processing} loadingLabel="Autorizando…">
                            Autorizar
                        </Button>
                    </FormEnd>
                </>
            )}
        </Form>
    );
}

/** The sealed case's allow-list (Art. 189 §1 CPC). The last member cannot be removed. */
export function Members({ caseId, confidentiality: c }: { caseId: number; confidentiality: Confidentiality }) {
    return (
        <PanelBlock title="Membros autorizados">
            <MemberList caseId={caseId} confidentiality={c} />
            {c.can_manage_members && c.candidates.length > 0 && (
                <FormFromButton
                    button="Autorizar pessoa"
                    form={(close) => <AddMember caseId={caseId} candidates={c.candidates} onDone={close} />}
                />
            )}
        </PanelBlock>
    );
}
