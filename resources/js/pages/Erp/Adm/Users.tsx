import { Head, Link, usePage } from '@inertiajs/react';

import { Notice } from '../../../components/adm/AdmUi';
import LeadDistribution from '../../../components/adm/LeadDistribution';
import { InviteForm, PendingInvites } from '../../../components/adm/users/InviteSection';
import { MembersTable } from '../../../components/adm/users/MembersTable';
import type { MemberRow, ProfileOption, SodOverrideRow, SodRuleSpec } from '../../../components/adm/users/model';
import { SodRules } from '../../../components/adm/users/SodRules';
import { buttonClasses } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    current_user_id: number;
    firm: { id: number; name: string; crm_auto_distribution_enabled: boolean };
    can_manage_distribution: boolean;
    members: MemberRow[];
    profiles: ProfileOption[];
    oab_sections: string[];
    sod_rules: SodRuleSpec[];
    sod_overrides: SodOverrideRow[];
}

function FlashMessages() {
    const { status, errors } = usePage<{
        status?: string;
        errors?: Record<string, string>;
    }>().props;
    const toast = typeof status === 'string' ? status : null;
    const memberError = errors?.member ?? errors?.sod ?? null;
    return (
        <>
            {toast && (
                <Notice tone="success" role="status">
                    {toast}
                </Notice>
            )}
            {memberError && (
                <Notice tone="danger" role="alert">
                    {memberError}
                </Notice>
            )}
        </>
    );
}

/** /adm/usuarios: invitations, team access profiles, supervision, OAB registrations and SoD rules. */
export default function Users(props: Props) {
    const { firm, members, profiles, can_manage_distribution: canManageDistribution } = props;
    const pendingInvites = members.filter((m) => m.status === 'convidado' && !m.removed);
    const teamMembers = members.filter((m) => m.status !== 'convidado');
    return (
        <ErpLayout
            firmName={firm.name}
            title="Equipe & Perfis de Acesso"
            description="Gerencie convites, status de acesso, perfis e regras de segregação de funções (SoD)."
            actions={
                <Link href="/adm/users/revisao-acessos" className={buttonClasses('secondary')}>
                    Revisão de acessos
                </Link>
            }
        >
            <Head title="Equipe & Perfis — ActaZ" />
            <div className="space-y-6">
                <FlashMessages />
                <InviteForm profiles={profiles} />
                {pendingInvites.length > 0 && <PendingInvites invites={pendingInvites} />}
                {canManageDistribution && (
                    <LeadDistribution
                        enabled={firm.crm_auto_distribution_enabled}
                        members={teamMembers.filter((member) => !member.removed)}
                    />
                )}
                <MembersTable
                    team={teamMembers}
                    profiles={profiles}
                    oabSections={props.oab_sections}
                    canManageDistribution={canManageDistribution}
                    currentUserId={props.current_user_id}
                    askCode={members.some((m) => m.user_id === props.current_user_id && m.two_factor_enabled)}
                />
                <SodRules rules={props.sod_rules} overrides={props.sod_overrides} />
            </div>
        </ErpLayout>
    );
}
