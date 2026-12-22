import { useState } from 'react';

import { Reveal } from '../../motion';
import { Button, Input } from '../../ui';
import { dangerOutline, warningOutline } from '../AdmUi';
import { useGuardedVisit } from '../useGuardedVisit';
import { type MemberRow, reactivateMember, removeMember, suspendMember } from './model';

/** Which row has the suspension reason open (one at a time) and its text. */
export function useSuspension() {
    const [memberId, setMemberId] = useState<number | null>(null);
    const [reason, setReason] = useState('');
    const cancel = () => {
        setMemberId(null);
        setReason('');
    };
    return { memberId, reason, setReason, start: setMemberId, cancel };
}

export type Suspension = ReturnType<typeof useSuspension>;

function SuspendControls({ member, suspension }: { member: MemberRow; suspension: Suspension }) {
    const { submitting, run } = useGuardedVisit();
    if (suspension.memberId !== member.id) {
        return (
            <button type="button" onClick={() => suspension.start(member.id)} className={warningOutline}>
                Suspender
            </button>
        );
    }
    const suspend = () => run((done) => suspendMember(member, suspension.reason, suspension.cancel, done));
    return (
        <Reveal className="flex flex-col items-end gap-1.5">
            <Input
                type="text"
                aria-label={`Motivo da suspensão de ${member.name}`}
                placeholder="Motivo da suspensão"
                value={suspension.reason}
                onChange={(e) => suspension.setReason(e.target.value)}
                className="min-w-48"
            />
            <div className="flex flex-wrap justify-end gap-1.5">
                <Button variant="danger" size="sm" loading={submitting} onClick={suspend}>
                    Confirmar suspensão
                </Button>
                <Button variant="secondary" size="sm" onClick={suspension.cancel}>
                    Cancelar
                </Button>
            </div>
        </Reveal>
    );
}

const removal = (member: MemberRow) =>
    ({
        title: `Remover ${member.name} do escritório?`,
        description:
            'O acesso é encerrado, as credenciais pessoais dele no cofre são excluídas e o nome e o e-mail nos registros passam a um pseudônimo. Esta ação não pode ser desfeita.',
        confirmLabel: 'Remover',
        tone: 'danger',
    }) as const;

/** Suspend, reactivate and remove. Hidden for removed members and for the current user. */
export function MemberActions({ member, suspension }: { member: MemberRow; suspension: Suspension }) {
    const { submitting, run } = useGuardedVisit();
    return (
        <div className="flex flex-col items-end gap-2">
            {member.status === 'ativo' && <SuspendControls member={member} suspension={suspension} />}
            {member.status === 'suspenso' && (
                <Button
                    variant="secondary"
                    size="sm"
                    aria-disabled={submitting}
                    onClick={() => run((done) => reactivateMember(member, done))}
                >
                    Reativar
                </Button>
            )}
            <button
                type="button"
                aria-disabled={submitting}
                onClick={() => run((done) => removeMember(member, done), removal(member))}
                aria-label={`Remover ${member.name} do escritório`}
                className={dangerOutline}
            >
                Remover
            </button>
        </div>
    );
}
