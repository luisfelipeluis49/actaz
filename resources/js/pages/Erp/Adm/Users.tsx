import { Head, router, usePage } from '@inertiajs/react';
import OabRegistrations, { type OabRegistration } from '../../../components/adm/OabRegistrations';
import ErpLayout from '../../../layouts/ErpLayout';

interface MemberRow {
    id: number;
    user_id: number;
    name: string;
    email: string;
    profile_id: number;
    profile_label: string;
    active: boolean;
    oab_registrations: OabRegistration[];
}

interface ProfileOption {
    id: number;
    name: string;
    label_pt: string;
}

interface Props {
    firm: { id: number; name: string };
    members: MemberRow[];
    profiles: ProfileOption[];
    oab_sections: string[];
}

export default function Users({ firm, members, profiles, oab_sections }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;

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

            <div className="overflow-hidden rounded-xl border border-slate-200 bg-white">
                <table className="min-w-full divide-y divide-slate-200 text-sm">
                    <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wider text-slate-600">
                        <tr>
                            <th className="px-6 py-3">Nome</th>
                            <th className="px-6 py-3">E-mail</th>
                            <th className="px-6 py-3">Perfil</th>
                            <th className="px-6 py-3">Status</th>
                            <th className="px-6 py-3">Inscrições OAB</th>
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
                                </td>
                                <td className="px-6 py-4">
                                    <span
                                        className={`inline-flex rounded-full px-2.5 py-0.5 text-xs font-medium ${
                                            member.active
                                                ? 'bg-emerald-100 text-emerald-800'
                                                : 'bg-slate-100 text-slate-600'
                                        }`}
                                    >
                                        {member.active ? 'Ativo' : 'Revogado'}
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
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>
        </ErpLayout>
    );
}
