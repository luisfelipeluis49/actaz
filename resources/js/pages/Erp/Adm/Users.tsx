import { Form, Head, Link, router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import LeadDistribution from '../../../components/adm/LeadDistribution';
import OabRegistrations, { type OabRegistration } from '../../../components/adm/OabRegistrations';
import { supervisionText as supervision } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

interface MemberRow {
    id: number;
    practice_areas: string[];
    user_id: number;
    name: string;
    email: string;
    profile_id: number;
    profile_label: string;
    supervision_kind: keyof typeof supervision.kinds | null;
    supervisor_membership_id: number | null;
    active: boolean;
    status: 'convidado' | 'ativo' | 'suspenso' | 'removido';
    removed: boolean;
    last_accessed_at: string | null;
    invited_at: string | null;
    invite_expires_at: string | null;
    suspended_at: string | null;
    suspension_reason: string | null;
    revision: number;
    oab_registrations: OabRegistration[];
}

interface ProfileSodConflict {
    rule_key: string;
    title_pt: string;
    left_permission: string;
    right_permission: string;
}

interface ProfileOption {
    id: number;
    name: string;
    label_pt: string;
    description: string;
    sod_conflicts: ProfileSodConflict[];
}

interface SodRuleSpec {
    key: string;
    title_pt: string;
    description_pt: string;
    refusal_pt: string;
    left_permission: string;
    right_permission: string;
}

interface SodOverrideRow {
    id: number;
    rule_key: string;
    justification: string;
    relaxed_by_user_id: number;
    relaxed_at: string;
}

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

function formatDatePtBr(iso: string | null): string {
    if (!iso) return 'Nunca';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleString('pt-BR', { timeZone: 'America/Sao_Paulo' });
}

function statusBadge(member: MemberRow): { label: string; classes: string } {
    if (member.removed || member.status === 'removido') {
        return { label: 'Removido', classes: 'bg-slate-100 text-slate-700' };
    }
    if (member.status === 'suspenso') {
        return { label: 'Suspenso', classes: 'bg-amber-100 text-amber-900' };
    }
    if (member.status === 'convidado') {
        return { label: 'Convidado', classes: 'bg-sky-100 text-sky-900' };
    }
    return { label: 'Ativo', classes: 'bg-emerald-100 text-emerald-900' };
}

export default function Users({
    current_user_id,
    firm,
    members,
    profiles,
    oab_sections,
    can_manage_distribution,
    sod_rules,
    sod_overrides,
}: Props) {
    const { status, errors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    const toast = typeof status === 'string' ? status : null;
    const memberError = errors?.member ?? errors?.sod ?? null;
    const [suspendingMemberId, setSuspendingMemberId] = useState<number | null>(null);
    const [suspendReason, setSuspendReason] = useState('');
    const [relaxingRuleKey, setRelaxingRuleKey] = useState<string | null>(null);
    const [relaxJustification, setRelaxJustification] = useState('');

    const pendingInvites = members.filter((m) => m.status === 'convidado' && !m.removed);
    const teamMembers = members.filter((m) => m.status !== 'convidado');

    const handleRemove = (member: MemberRow) => {
        if (
            window.confirm(
                `Remover ${member.name} do escritório? O acesso é encerrado, as credenciais pessoais dele no cofre são excluídas e o nome e o e-mail nos registros passam a um pseudônimo. Esta ação não pode ser desfeita.`,
            )
        ) {
            router.delete(`/adm/users/${member.id}`, { preserveScroll: true });
        }
    };

    const handleProfileChange = (member: MemberRow, profileId: number) => {
        router.patch(
            `/adm/users/${member.id}`,
            { profile_id: profileId, revision: member.revision },
            { preserveScroll: true },
        );
    };

    const handleSuspendSubmit = (member: MemberRow) => {
        router.post(
            `/adm/users/${member.id}/suspender`,
            { revision: member.revision, reason: suspendReason },
            {
                preserveScroll: true,
                onSuccess: () => {
                    setSuspendingMemberId(null);
                    setSuspendReason('');
                },
            },
        );
    };

    const handleReactivate = (member: MemberRow) => {
        router.post(`/adm/users/${member.id}/reativar`, { revision: member.revision }, { preserveScroll: true });
    };

    const handleResendInvite = (member: MemberRow) => {
        router.post(
            `/adm/users/${member.id}/convite/reenviar`,
            { revision: member.revision },
            { preserveScroll: true },
        );
    };

    const handleCancelInvite = (member: MemberRow) => {
        router.delete(`/adm/users/${member.id}/convite`, {
            data: { revision: member.revision },
            preserveScroll: true,
        });
    };

    const handleRelaxSubmit = (ruleKey: string) => {
        router.post(
            '/adm/users/sod-overrides',
            { rule_key: ruleKey, justification: relaxJustification },
            {
                preserveScroll: true,
                onSuccess: () => {
                    setRelaxingRuleKey(null);
                    setRelaxJustification('');
                },
            },
        );
    };

    const handleRestoreSod = (ruleKey: string) => {
        router.delete(`/adm/users/sod-overrides/${ruleKey}`, { preserveScroll: true });
    };

    return (
        <ErpLayout firmName={firm.name} title="Equipe & Perfis de Acesso">
            <Head title="Equipe & Perfis — ActaZ" />

            <div className="mb-6 flex flex-wrap items-center justify-between gap-3">
                <p className="text-sm text-slate-700">
                    Gerencie convites, status de acesso, perfis e regras de segregação de funções (SoD).
                </p>
                <Link
                    href="/adm/users/revisao-acessos"
                    className="rounded-lg border border-slate-800 bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800"
                >
                    Revisão de acessos
                </Link>
            </div>

            {toast && (
                <div className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-900">
                    {toast}
                </div>
            )}

            {memberError && (
                <div
                    role="alert"
                    className="mb-4 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-900"
                >
                    {memberError}
                </div>
            )}

            <section className="mb-6 rounded-xl border border-slate-200 bg-white p-5">
                <h2 className="text-base font-semibold text-slate-900">Convidar membro</h2>
                <Form method="post" action="/adm/users/convites" className="mt-4 grid gap-4 sm:grid-cols-4">
                    {({ processing, errors: inviteErrors }) => (
                        <>
                            <div>
                                <label htmlFor="invite-name" className="block text-xs font-semibold text-slate-700">
                                    Nome
                                </label>
                                <input
                                    id="invite-name"
                                    name="name"
                                    type="text"
                                    required
                                    className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                />
                                {inviteErrors.name && (
                                    <p role="alert" className="mt-1 text-xs text-red-800">
                                        {inviteErrors.name}
                                    </p>
                                )}
                            </div>
                            <div>
                                <label htmlFor="invite-email" className="block text-xs font-semibold text-slate-700">
                                    E-mail
                                </label>
                                <input
                                    id="invite-email"
                                    name="email"
                                    type="email"
                                    required
                                    className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                />
                                {inviteErrors.email && (
                                    <p role="alert" className="mt-1 text-xs text-red-800">
                                        {inviteErrors.email}
                                    </p>
                                )}
                            </div>
                            <div>
                                <label htmlFor="invite-profile" className="block text-xs font-semibold text-slate-700">
                                    Perfil de acesso
                                </label>
                                <select
                                    id="invite-profile"
                                    name="profile_id"
                                    defaultValue={profiles[1]?.id ?? profiles[0]?.id}
                                    className="mt-1 w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm"
                                >
                                    {profiles.map((p) => (
                                        <option key={p.id} value={p.id}>
                                            {p.label_pt}
                                        </option>
                                    ))}
                                </select>
                            </div>
                            <div className="flex items-end">
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="w-full rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800"
                                >
                                    Enviar convite
                                </button>
                            </div>
                        </>
                    )}
                </Form>
            </section>

            {pendingInvites.length > 0 && (
                <section className="mb-6 rounded-xl border border-sky-200 bg-sky-50/40 p-5">
                    <h2 className="mb-3 text-base font-semibold text-slate-900">Convites pendentes</h2>
                    <div className="overflow-x-auto rounded-lg border border-slate-200 bg-white">
                        <table className="min-w-full divide-y divide-slate-200 text-sm">
                            <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                                <tr>
                                    <th className="px-4 py-2">Nome</th>
                                    <th className="px-4 py-2">E-mail</th>
                                    <th className="px-4 py-2">Perfil</th>
                                    <th className="px-4 py-2">Expira em</th>
                                    <th className="px-4 py-2 text-right">Ações</th>
                                </tr>
                            </thead>
                            <tbody className="divide-y divide-slate-200">
                                {pendingInvites.map((invite) => (
                                    <tr key={invite.id}>
                                        <td className="px-4 py-2.5 font-medium text-slate-900">{invite.name}</td>
                                        <td className="px-4 py-2.5 text-slate-700">{invite.email}</td>
                                        <td className="px-4 py-2.5 text-slate-700">{invite.profile_label}</td>
                                        <td className="px-4 py-2.5 text-slate-700">
                                            {formatDatePtBr(invite.invite_expires_at)}
                                        </td>
                                        <td className="px-4 py-2.5 text-right">
                                            <div className="inline-flex gap-2">
                                                <button
                                                    type="button"
                                                    onClick={() => handleResendInvite(invite)}
                                                    className="rounded-lg border border-slate-300 px-2.5 py-1 text-xs font-medium text-slate-800 hover:bg-slate-50"
                                                >
                                                    Reenviar
                                                </button>
                                                <button
                                                    type="button"
                                                    onClick={() => handleCancelInvite(invite)}
                                                    className="rounded-lg border border-red-300 px-2.5 py-1 text-xs font-medium text-red-800 hover:bg-red-50"
                                                >
                                                    Cancelar
                                                </button>
                                            </div>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>
            )}

            {can_manage_distribution && (
                <LeadDistribution
                    enabled={firm.crm_auto_distribution_enabled}
                    members={teamMembers.filter((member) => !member.removed)}
                />
            )}

            <div className="mb-8 overflow-x-auto rounded-xl border border-slate-200 bg-white">
                <table className="min-w-full divide-y divide-slate-200 text-sm">
                    <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                        <tr>
                            <th className="px-6 py-3">Nome</th>
                            <th className="px-6 py-3">E-mail</th>
                            <th className="px-6 py-3">Perfil</th>
                            <th className="px-6 py-3">Status</th>
                            <th className="px-6 py-3">Último acesso</th>
                            <th className="px-6 py-3">Inscrições OAB</th>
                            <th className="px-6 py-3">
                                <span className="sr-only">Ações</span>
                            </th>
                        </tr>
                    </thead>
                    <tbody className="divide-y divide-slate-200">
                        {teamMembers.map((member) => {
                            const badge = statusBadge(member);
                            const currentProfile = profiles.find((p) => p.id === member.profile_id);
                            return (
                                <tr key={member.id}>
                                    <td className="px-6 py-4 font-medium text-slate-900">{member.name}</td>
                                    <td className="px-6 py-4 text-slate-600">{member.email}</td>
                                    <td className="px-6 py-4">
                                        <select
                                            aria-label={`Perfil de ${member.name}`}
                                            disabled={member.removed}
                                            value={member.profile_id}
                                            onChange={(e) => handleProfileChange(member, Number(e.target.value))}
                                            className="rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm"
                                        >
                                            {profiles.map((profile) => (
                                                <option key={profile.id} value={profile.id}>
                                                    {profile.label_pt}
                                                </option>
                                            ))}
                                        </select>
                                        {currentProfile &&
                                            currentProfile.sod_conflicts.length > 0 &&
                                            !member.removed && (
                                                <p className="mt-1 text-xs text-amber-900">
                                                    Aviso SoD:{' '}
                                                    {currentProfile.sod_conflicts.map((c) => c.title_pt).join('; ')}
                                                </p>
                                            )}
                                        {can_manage_distribution && !member.removed && member.supervision_kind && (
                                            <Form
                                                aria-label={`${supervision.kind} · ${member.name}`}
                                                method="patch"
                                                action={`/adm/users/${member.id}`}
                                                className="mt-3 grid gap-2"
                                                errorBag={`supervision-${member.id}`}
                                                options={{ preserveScroll: true }}
                                                transform={(data) => ({
                                                    ...data,
                                                    profile_id: member.profile_id,
                                                    revision: member.revision,
                                                    supervisor_membership_id: data.supervisor_membership_id
                                                        ? Number(data.supervisor_membership_id)
                                                        : null,
                                                })}
                                            >
                                                {({ processing, errors: fields }) => (
                                                    <>
                                                        <label htmlFor={`kind-${member.id}`}>{supervision.kind}</label>
                                                        <select
                                                            key={`kind-${member.supervision_kind}`}
                                                            id={`kind-${member.id}`}
                                                            name="supervision_kind"
                                                            defaultValue={member.supervision_kind ?? ''}
                                                            className="rounded border border-slate-500 p-2"
                                                            aria-invalid={Boolean(fields.supervision_kind)}
                                                            aria-describedby={
                                                                fields.supervision_kind ||
                                                                fields.supervisor_membership_id
                                                                    ? `supervision-error-${member.id}`
                                                                    : undefined
                                                            }
                                                        >
                                                            {Object.entries(supervision.kinds).map(([key, label]) => (
                                                                <option key={key} value={key}>
                                                                    {label}
                                                                </option>
                                                            ))}
                                                        </select>
                                                        <label htmlFor={`supervisor-${member.id}`}>
                                                            {supervision.supervisor}
                                                        </label>
                                                        <select
                                                            key={`supervisor-${member.supervisor_membership_id}`}
                                                            id={`supervisor-${member.id}`}
                                                            name="supervisor_membership_id"
                                                            defaultValue={member.supervisor_membership_id ?? ''}
                                                            className="rounded border border-slate-500 p-2"
                                                            aria-invalid={Boolean(fields.supervisor_membership_id)}
                                                            aria-describedby={
                                                                fields.supervision_kind ||
                                                                fields.supervisor_membership_id
                                                                    ? `supervision-error-${member.id}`
                                                                    : undefined
                                                            }
                                                        >
                                                            <option value="">{supervision.noSupervisor}</option>
                                                            {teamMembers
                                                                .filter(
                                                                    (candidate) =>
                                                                        candidate.id !== member.id &&
                                                                        candidate.active &&
                                                                        !candidate.removed &&
                                                                        profiles.some(
                                                                            (profile) =>
                                                                                profile.id === candidate.profile_id &&
                                                                                [
                                                                                    'Administrator',
                                                                                    'AutonomousLawyer',
                                                                                ].includes(profile.name),
                                                                        ),
                                                                )
                                                                .map((candidate) => (
                                                                    <option key={candidate.id} value={candidate.id}>
                                                                        {candidate.name}
                                                                    </option>
                                                                ))}
                                                        </select>
                                                        {(fields.supervision_kind ||
                                                            fields.supervisor_membership_id) && (
                                                            <p
                                                                id={`supervision-error-${member.id}`}
                                                                role="alert"
                                                                className="text-red-800"
                                                            >
                                                                {fields.supervision_kind ||
                                                                    fields.supervisor_membership_id}
                                                            </p>
                                                        )}
                                                        <button
                                                            type="submit"
                                                            disabled={processing}
                                                            className="rounded border border-slate-500 px-3 py-2"
                                                        >
                                                            {supervision.save}
                                                        </button>
                                                    </>
                                                )}
                                            </Form>
                                        )}
                                    </td>
                                    <td className="px-6 py-4">
                                        <span
                                            className={`inline-flex rounded-full px-2.5 py-0.5 text-xs font-medium ${badge.classes}`}
                                        >
                                            {badge.label}
                                        </span>
                                        {member.status === 'suspenso' && member.suspension_reason && (
                                            <p className="mt-1 text-xs text-slate-600">{member.suspension_reason}</p>
                                        )}
                                    </td>
                                    <td className="px-6 py-4 text-xs text-slate-700">
                                        {formatDatePtBr(member.last_accessed_at)}
                                    </td>
                                    <td className="px-6 py-4">
                                        <OabRegistrations
                                            memberId={member.id}
                                            memberName={member.name}
                                            registrations={member.oab_registrations}
                                            sections={oab_sections}
                                        />
                                    </td>
                                    <td className="px-6 py-4 text-right">
                                        {!member.removed && member.user_id !== current_user_id && (
                                            <div className="flex flex-col items-end gap-2">
                                                {member.status === 'ativo' && (
                                                    <>
                                                        {suspendingMemberId === member.id ? (
                                                            <div className="flex flex-col items-end gap-1.5">
                                                                <input
                                                                    type="text"
                                                                    aria-label={`Motivo da suspensão de ${member.name}`}
                                                                    placeholder="Motivo da suspensão"
                                                                    value={suspendReason}
                                                                    onChange={(e) => setSuspendReason(e.target.value)}
                                                                    className="rounded border border-slate-300 px-2 py-1 text-xs"
                                                                />
                                                                <div className="flex gap-1.5">
                                                                    <button
                                                                        type="button"
                                                                        onClick={() => handleSuspendSubmit(member)}
                                                                        className="rounded bg-amber-800 px-2.5 py-1 text-xs font-medium text-white hover:bg-amber-900"
                                                                    >
                                                                        Confirmar suspensão
                                                                    </button>
                                                                    <button
                                                                        type="button"
                                                                        onClick={() => {
                                                                            setSuspendingMemberId(null);
                                                                            setSuspendReason('');
                                                                        }}
                                                                        className="rounded border border-slate-300 px-2 py-1 text-xs text-slate-700"
                                                                    >
                                                                        Cancelar
                                                                    </button>
                                                                </div>
                                                            </div>
                                                        ) : (
                                                            <button
                                                                type="button"
                                                                onClick={() => setSuspendingMemberId(member.id)}
                                                                className="rounded-lg border border-amber-400 px-2.5 py-1 text-xs font-medium text-amber-900 hover:bg-amber-50"
                                                            >
                                                                Suspender
                                                            </button>
                                                        )}
                                                    </>
                                                )}
                                                {member.status === 'suspenso' && (
                                                    <button
                                                        type="button"
                                                        onClick={() => handleReactivate(member)}
                                                        className="rounded-lg border border-emerald-400 px-2.5 py-1 text-xs font-medium text-emerald-900 hover:bg-emerald-50"
                                                    >
                                                        Reativar
                                                    </button>
                                                )}
                                                <button
                                                    type="button"
                                                    onClick={() => handleRemove(member)}
                                                    aria-label={`Remover ${member.name} do escritório`}
                                                    className="rounded-lg border border-red-300 px-2.5 py-1 text-xs font-medium text-red-700 hover:bg-red-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-red-700"
                                                >
                                                    Remover
                                                </button>
                                            </div>
                                        )}
                                    </td>
                                </tr>
                            );
                        })}
                    </tbody>
                </table>
            </div>

            <section className="rounded-xl border border-slate-200 bg-white p-6">
                <h2 className="text-base font-semibold text-slate-900">Segregação de Funções (SoD)</h2>
                <p className="mt-1 text-sm text-slate-600">
                    Regras fixas aplicadas no servidor. Em escritórios individuais, o administrador pode flexibilizar
                    uma regra mediante justificativa registrada em auditoria.
                </p>

                <div className="mt-4 divide-y divide-slate-200">
                    {sod_rules.map((rule) => {
                        const activeOverride = sod_overrides.find((o) => o.rule_key === rule.key);
                        return (
                            <div key={rule.key} className="flex flex-wrap items-start justify-between gap-4 py-3">
                                <div className="max-w-2xl">
                                    <p className="text-sm font-medium text-slate-900">{rule.title_pt}</p>
                                    <p className="text-xs text-slate-600">{rule.description_pt}</p>
                                    {activeOverride && (
                                        <p className="mt-1 text-xs text-amber-900">
                                            Flexibilizada — Justificativa: {activeOverride.justification}
                                        </p>
                                    )}
                                </div>
                                <div>
                                    {activeOverride ? (
                                        <button
                                            type="button"
                                            onClick={() => handleRestoreSod(rule.key)}
                                            className="rounded-lg border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50"
                                        >
                                            Restaurar regra
                                        </button>
                                    ) : relaxingRuleKey === rule.key ? (
                                        <div className="flex flex-col items-end gap-1.5">
                                            <input
                                                type="text"
                                                aria-label={`Justificativa para ${rule.title_pt}`}
                                                placeholder="Justificativa (mín. 10 caracteres)"
                                                value={relaxJustification}
                                                onChange={(e) => setRelaxJustification(e.target.value)}
                                                className="w-64 rounded border border-slate-300 px-2.5 py-1 text-xs"
                                            />
                                            <div className="flex gap-1.5">
                                                <button
                                                    type="button"
                                                    onClick={() => handleRelaxSubmit(rule.key)}
                                                    className="rounded bg-slate-900 px-2.5 py-1 text-xs font-medium text-white"
                                                >
                                                    Salvar flexibilização
                                                </button>
                                                <button
                                                    type="button"
                                                    onClick={() => {
                                                        setRelaxingRuleKey(null);
                                                        setRelaxJustification('');
                                                    }}
                                                    className="rounded border border-slate-300 px-2 py-1 text-xs text-slate-700"
                                                >
                                                    Cancelar
                                                </button>
                                            </div>
                                        </div>
                                    ) : (
                                        <button
                                            type="button"
                                            onClick={() => setRelaxingRuleKey(rule.key)}
                                            className="rounded-lg border border-amber-400 px-3 py-1.5 text-xs font-medium text-amber-900 hover:bg-amber-50"
                                        >
                                            Flexibilizar
                                        </button>
                                    )}
                                </div>
                            </div>
                        );
                    })}
                </div>
            </section>
        </ErpLayout>
    );
}
