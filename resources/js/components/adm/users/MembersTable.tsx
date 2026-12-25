import { Badge, Select, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../../ui';
import OabRegistrations from '../OabRegistrations';
import { LeftWork } from './LeftWork';
import { MemberActions, type Suspension, useSuspension } from './MemberActions';
import {
    changeProfile,
    formatDatePtBr,
    type MemberRow,
    type ProfileOption,
    statusBadge,
    supervisorCandidates,
} from './model';
import { SupervisionForm } from './SupervisionForm';

type TableContext = {
    team: MemberRow[];
    profiles: ProfileOption[];
    oabSections: string[];
    canManageDistribution: boolean;
    currentUserId: number;
    /** Whether the administrator uses the second factor, and so must give a code to reset another one. */
    askCode: boolean;
};

function ProfileCell({ member, ctx }: { member: MemberRow; ctx: TableContext }) {
    const conflicts = ctx.profiles.find((p) => p.id === member.profile_id)?.sod_conflicts ?? [];
    return (
        <TableCell className="min-w-52">
            <Select
                aria-label={`Perfil de ${member.name}`}
                disabled={member.removed}
                value={member.profile_id}
                onChange={(e) => changeProfile(member, Number(e.target.value))}
                options={ctx.profiles.map((profile) => ({ value: String(profile.id), label: profile.label_pt }))}
            />
            {conflicts.length > 0 && !member.removed && (
                <p className="mt-1 text-xs font-medium text-warning">
                    Aviso SoD: {conflicts.map((c) => c.title_pt).join('; ')}
                </p>
            )}
            {ctx.canManageDistribution && !member.removed && member.supervision_kind && (
                <SupervisionForm member={member} candidates={supervisorCandidates(member, ctx.team, ctx.profiles)} />
            )}
        </TableCell>
    );
}

function StatusCell({ member }: { member: MemberRow }) {
    const badge = statusBadge(member);
    return (
        <TableCell>
            <Badge tone={badge.tone}>{badge.label}</Badge>
            {member.status === 'suspenso' && member.suspension_reason && (
                <p className="mt-1 text-xs text-foreground-muted">{member.suspension_reason}</p>
            )}
        </TableCell>
    );
}

function MemberTableRow({ member, ctx, suspension }: { member: MemberRow; ctx: TableContext; suspension: Suspension }) {
    return (
        <TableRow>
            <TableCell className="font-medium">{member.name}</TableCell>
            <TableCell className="text-foreground-muted">{member.email}</TableCell>
            <ProfileCell member={member} ctx={ctx} />
            <StatusCell member={member} />
            <TableCell className="text-xs text-foreground-muted tabular-nums">
                {formatDatePtBr(member.last_accessed_at)}
            </TableCell>
            <TableCell className="min-w-72">
                <OabRegistrations
                    memberId={member.id}
                    memberName={member.name}
                    registrations={member.oab_registrations}
                    sections={ctx.oabSections}
                />
            </TableCell>
            <TableCell className="text-right">
                {member.left_work && <LeftWork member={member} />}
                {!member.removed && member.user_id !== ctx.currentUserId && (
                    <MemberActions member={member} suspension={suspension} askCode={ctx.askCode} />
                )}
            </TableCell>
        </TableRow>
    );
}

/** Team members (not pending invites): profile, supervision, status, OAB and access actions. */
export function MembersTable(ctx: TableContext) {
    const suspension = useSuspension();
    return (
        <Table caption="Membros da equipe" captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>Nome</TableHeaderCell>
                    <TableHeaderCell>E-mail</TableHeaderCell>
                    <TableHeaderCell>Perfil</TableHeaderCell>
                    <TableHeaderCell>Status</TableHeaderCell>
                    <TableHeaderCell>Último acesso</TableHeaderCell>
                    <TableHeaderCell>Inscrições OAB</TableHeaderCell>
                    <TableHeaderCell>
                        <span className="sr-only">Ações</span>
                    </TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {ctx.team.map((member) => (
                    <MemberTableRow key={member.id} member={member} ctx={ctx} suspension={suspension} />
                ))}
            </TableBody>
        </Table>
    );
}
