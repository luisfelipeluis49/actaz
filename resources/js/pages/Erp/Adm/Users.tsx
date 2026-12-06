import { supervisionText as supervision } from '../../../i18n/crm';
import LeadDistribution from '../../../components/adm/LeadDistribution';
import { Form, Head, router, usePage } from '@inertiajs/react';
import OabRegistrations, { type OabRegistration } from '../../../components/adm/OabRegistrations';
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
    /** Removed from the firm (#105): soft delete, personal data pseudonymized. */
    removed: boolean;
    oab_registrations: OabRegistration[];
}

interface ProfileOption {
    id: number;
    name: string;
    label_pt: string;
}

interface Props {
    current_user_id: number;
    firm: { id: number; name: string; crm_auto_distribution_enabled: boolean };
    can_manage_distribution: boolean;
    members: MemberRow[];
    profiles: ProfileOption[];
    oab_sections: string[];
}

export default function Users({
    current_user_id,
    firm,
    members,
    profiles,
    oab_sections,
    can_manage_distribution,
}: Props) {
    const { status, errors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    const toast = typeof status === 'string' ? status : null;
    const removalError = errors?.member ?? null;

    const handleRemove = (member: MemberRow) => {
        if (
            window.confirm(
                `Remover ${member.name} do escritório? O acesso é encerrado, as credenciais pessoais dele no cofre são excluídas e o nome e o e-mail nos registros passam a um pseudônimo. Esta ação não pode ser desfeita.`,
            )
        ) {
            router.delete(`/adm/users/${member.id}`, { preserveScroll: true });
        }
    };

    const handleProfileChange = (memberId: number, profileId: number) => {
        router.patch(`/adm/users/${memberId}`, { profile_id: profileId });
    };

    return (
        <ErpLayout firmName={firm.name} title="Usuários & Perfis de Acesso">
            <Head title="Usuários & Perfis — ActaZ" />

            {toast && (
                <div className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800">
                    {toast}
                </div>
            )}

            {removalError && (
                <div
                    role="alert"
                    className="mb-4 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-800"
                >
                    {removalError}
                </div>
            )}

            {can_manage_distribution && (
                <LeadDistribution
                    enabled={firm.crm_auto_distribution_enabled}
                    members={members.filter((member) => !member.removed)}
                />
            )}

            <div className="overflow-x-auto rounded-xl border border-slate-200 bg-white">
                <table className="min-w-full divide-y divide-slate-200 text-sm">
                    <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                        <tr>
                            <th className="px-6 py-3">Nome</th>
                            <th className="px-6 py-3">E-mail</th>
                            <th className="px-6 py-3">Perfil</th>
                            <th className="px-6 py-3">Status</th>
                            <th className="px-6 py-3">Inscrições OAB</th>
                            <th className="px-6 py-3">
                                <span className="sr-only">Ações</span>
                            </th>
                        </tr>
                    </thead>
                    <tbody className="divide-y divide-slate-200">
                        {members.map((member) => (
                            <tr key={member.id}>
                                <td className="px-6 py-4 font-medium text-slate-900">{member.name}</td>
                                <td className="px-6 py-4 text-slate-600">{member.email}</td>
                                <td className="px-6 py-4">
                                    <select
                                        aria-label={`Perfil de ${member.name}`}
                                        disabled={member.removed}
                                        value={member.profile_id}
                                        onChange={(e) => handleProfileChange(member.id, Number(e.target.value))}
                                        className="rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm"
                                    >
                                        {profiles.map((profile) => (
                                            <option key={profile.id} value={profile.id}>
                                                {profile.label_pt}
                                            </option>
                                        ))}
                                    </select>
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
                                                            fields.supervision_kind || fields.supervisor_membership_id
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
                                                            fields.supervision_kind || fields.supervisor_membership_id
                                                                ? `supervision-error-${member.id}`
                                                                : undefined
                                                        }
                                                    >
                                                        <option value="">{supervision.noSupervisor}</option>
                                                        {members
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
                                                    {(fields.supervision_kind || fields.supervisor_membership_id) && (
                                                        <p
                                                            id={`supervision-error-${member.id}`}
                                                            role="alert"
                                                            className="text-red-800"
                                                        >
                                                            {fields.supervision_kind || fields.supervisor_membership_id}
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
                                        className={`inline-flex rounded-full px-2.5 py-0.5 text-xs font-medium ${
                                            member.active
                                                ? 'bg-emerald-100 text-emerald-800'
                                                : 'bg-slate-100 text-slate-600'
                                        }`}
                                    >
                                        {member.removed ? 'Removido' : member.active ? 'Ativo' : 'Revogado'}
                                    </span>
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
                                        <button
                                            type="button"
                                            onClick={() => handleRemove(member)}
                                            aria-label={`Remover ${member.name} do escritório`}
                                            className="rounded-lg border border-red-300 px-2.5 py-1 text-xs font-medium text-red-700 hover:bg-red-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-red-700"
                                        >
                                            Remover
                                        </button>
                                    )}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>
        </ErpLayout>
    );
}
