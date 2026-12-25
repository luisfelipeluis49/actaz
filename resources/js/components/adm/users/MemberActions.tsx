import { useState } from 'react';

import { teamText } from '../../../i18n/team';
import { Reveal } from '../../motion';
import { Button, Input } from '../../ui';
import { dangerOutline, warningOutline } from '../AdmUi';
import { useGuardedVisit } from '../useGuardedVisit';
import { type MemberRow, reactivateMember, suspendMember } from './model';
import { OpenWorkNote, RemoveMemberDialog } from './RemoveMemberDialog';
import { ResetTwoFactorDialog } from './ResetTwoFactorDialog';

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
            <OpenWorkNote member={member} />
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

type OpenDialog = 'removal' | 'twoFactor';

type DialogProps = { open: OpenDialog; member: MemberRow; askCode: boolean; onClose: () => void };

/** The cell of the table is right-aligned, and a dialog inherits that. */
function MemberDialog({ open, member, askCode, onClose }: DialogProps) {
    return (
        <div className="text-left">
            {open === 'removal' && <RemoveMemberDialog member={member} onClose={onClose} />}
            {open === 'twoFactor' && <ResetTwoFactorDialog member={member} askCode={askCode} onClose={onClose} />}
        </div>
    );
}

type Props = { member: MemberRow; suspension: Suspension; askCode: boolean };

/** Suspend, reactivate, reset the second factor and remove. Hidden for removed members and for the current user. */
export function MemberActions({ member, suspension, askCode }: Props) {
    const { submitting, run } = useGuardedVisit();
    const [dialog, setDialog] = useState<OpenDialog | null>(null);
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
            {member.status === 'ativo' && member.two_factor_enabled && (
                <button
                    type="button"
                    onClick={() => setDialog('twoFactor')}
                    aria-label={teamText.twoFactor.openFor(member.name)}
                    className={warningOutline}
                >
                    {teamText.twoFactor.open}
                </button>
            )}
            <button
                type="button"
                onClick={() => setDialog('removal')}
                aria-label={`Remover ${member.name} do escritório`}
                className={dangerOutline}
            >
                Remover
            </button>
            {dialog && <MemberDialog open={dialog} member={member} askCode={askCode} onClose={() => setDialog(null)} />}
        </div>
    );
}
