import { Form, Link, router } from '@inertiajs/react';
import { formatTimestampBR } from '../../i18n/cases';
import CredentialReveal from './CredentialReveal';
import SealedBadge from './SealedBadge';

/** Props built by `law::confidentiality::for_case` (#28, #99). */
export interface Confidentiality {
    is_sealed: boolean;
    strict_seal: boolean;
    can_manage_strict: boolean;
    strict_needs_membership: boolean;
    views: { user_name: string | null; surface: string; viewed_at: string }[];
    can_manage_members: boolean;
    members: { user_id: number; name: string; added_at: string }[];
    candidates: { id: number; name: string }[];
    can_view_credentials: boolean;
    can_manage_credentials: boolean;
    credentials: { id: number; portal_name: string; court_ref: string | null }[];
}

/** Where a sealed case was opened (`models::sealed_case_view::SURFACE_*`). */
const VIEW_SURFACES: Record<string, string> = {
    dossier: 'Dossiê',
    case_edit: 'Edição do processo',
    deadline: 'Prazo',
    filing_proof: 'Comprovante de protocolo',
    publication: 'Publicação',
    publication_review: 'Revisão de publicação',
};

/**
 * Dossier panel: the sealed case's allow-list (Art. 189 §1 CPC), strict secrecy and view log (#99), and the case's
 * court credentials.
 */
export default function CaseConfidentialityPanel({
    caseId,
    confidentiality,
}: {
    caseId: number;
    confidentiality: Confidentiality;
}) {
    const {
        is_sealed,
        strict_seal,
        can_manage_strict,
        strict_needs_membership,
        views,
        can_manage_members,
        members,
        candidates,
        can_view_credentials,
        credentials,
    } = confidentiality;
    if (!is_sealed && !can_view_credentials) {
        return null;
    }

    return (
        <section aria-labelledby="case-confidentiality" className="rounded-xl border border-slate-200 bg-white p-6">
            <h2 id="case-confidentiality" className="mb-4 text-base font-semibold text-slate-900">
                Sigilo e credenciais
            </h2>

            {is_sealed && (
                <div className="mb-6">
                    <SealedBadge />
                    <p className="mt-2 text-sm text-slate-600">
                        {strict_seal
                            ? 'Sigilo estrito: só os membros abaixo e os administradores do escritório veem este processo (art. 189, § 1º, do CPC). Os acessos ficam registrados.'
                            : 'Só os membros abaixo, os sócios (perfil com gestão de sigilo) e os administradores veem este processo (art. 189, § 1º, do CPC).'}
                    </p>
                    {(can_manage_strict || strict_needs_membership) && (
                        <div className="mt-3 rounded-lg border border-amber-200 bg-amber-50/60 p-3">
                            <p id="case-strict-seal-hint" className="text-xs text-slate-700">
                                Com o sigilo estrito, os sócios que não estão na lista deixam de ver o processo, seus
                                prazos, publicações, audiências e credenciais; os administradores continuam vendo. Para
                                ativá-lo, você precisa estar na lista de membros autorizados.
                            </p>
                            {can_manage_strict ? (
                                <button
                                    type="button"
                                    aria-describedby="case-strict-seal-hint"
                                    aria-pressed={strict_seal}
                                    onClick={() =>
                                        router.put(
                                            `/erp/juridico/cases/${caseId}/sigilo-estrito`,
                                            { strict: !strict_seal },
                                            { preserveScroll: true },
                                        )
                                    }
                                    className="mt-2 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                                >
                                    {strict_seal ? 'Desativar sigilo estrito' : 'Ativar sigilo estrito'}
                                </button>
                            ) : (
                                <p className="mt-2 text-xs font-medium text-slate-800">
                                    Autorize-se na lista abaixo para poder ativar o sigilo estrito.
                                </p>
                            )}
                        </div>
                    )}
                    <ul className="mt-3 divide-y divide-slate-100">
                        {members.map((member) => (
                            <li key={member.user_id} className="flex items-center justify-between gap-2 py-2 text-sm">
                                <span>
                                    <span className="font-medium text-slate-900">{member.name}</span>
                                    <span className="block text-xs text-slate-500">
                                        Desde {formatTimestampBR(member.added_at)}
                                    </span>
                                </span>
                                {can_manage_members && members.length > 1 && (
                                    <button
                                        type="button"
                                        onClick={() =>
                                            router.delete(`/erp/juridico/cases/${caseId}/membros/${member.user_id}`, {
                                                preserveScroll: true,
                                            })
                                        }
                                        className="rounded-lg border border-slate-300 px-2 py-1 text-xs text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900"
                                        aria-label={`Remover acesso de ${member.name}`}
                                    >
                                        Remover
                                    </button>
                                )}
                            </li>
                        ))}
                    </ul>
                    {can_manage_members && candidates.length > 0 && (
                        <Form
                            action={`/erp/juridico/cases/${caseId}/membros`}
                            method="post"
                            options={{ preserveScroll: true }}
                            className="mt-3 flex flex-wrap items-end gap-2"
                        >
                            {({ errors, processing }) => (
                                <>
                                    <div className="grow">
                                        <label
                                            htmlFor="case-member-user_id"
                                            className="mb-1 block text-xs font-medium text-slate-700"
                                        >
                                            Autorizar membro
                                        </label>
                                        <select
                                            id="case-member-user_id"
                                            name="user_id"
                                            aria-invalid={Boolean(errors.user_id)}
                                            aria-describedby={errors.user_id ? 'case-member-user_id-error' : undefined}
                                            className="w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-sm focus:outline-none focus-visible:ring-2 focus-visible:ring-slate-900"
                                        >
                                            {candidates.map((person) => (
                                                <option key={person.id} value={person.id}>
                                                    {person.name}
                                                </option>
                                            ))}
                                        </select>
                                    </div>
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-medium text-white hover:bg-slate-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900 disabled:opacity-50"
                                    >
                                        Autorizar
                                    </button>
                                    {errors.user_id && (
                                        <p id="case-member-user_id-error" className="w-full text-xs text-red-600">
                                            {errors.user_id}
                                        </p>
                                    )}
                                </>
                            )}
                        </Form>
                    )}

                    <h3 className="mt-6 text-xs font-medium uppercase tracking-wider text-slate-500">
                        Registro de acessos
                    </h3>
                    {views.length === 0 ? (
                        <p className="mt-2 text-sm text-slate-600">Nenhum acesso registrado.</p>
                    ) : (
                        <table className="mt-2 w-full text-left text-sm">
                            <caption className="sr-only">Últimos acessos a este processo sigiloso</caption>
                            <thead>
                                <tr className="text-xs text-slate-500">
                                    <th scope="col" className="py-1 font-medium">
                                        Quem
                                    </th>
                                    <th scope="col" className="py-1 font-medium">
                                        Onde
                                    </th>
                                    <th scope="col" className="py-1 font-medium">
                                        Quando
                                    </th>
                                </tr>
                            </thead>
                            <tbody className="divide-y divide-slate-100">
                                {views.map((view, index) => (
                                    <tr key={`${view.viewed_at}-${index}`}>
                                        <td className="py-1.5 text-slate-900">{view.user_name ?? '—'}</td>
                                        <td className="py-1.5 text-slate-700">
                                            {VIEW_SURFACES[view.surface] ?? view.surface}
                                        </td>
                                        <td className="py-1.5 text-slate-700">{formatTimestampBR(view.viewed_at)}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    )}
                </div>
            )}

            {can_view_credentials && (
                <div>
                    <h3 className="text-xs font-medium uppercase tracking-wider text-slate-500">
                        Credenciais de portais
                    </h3>
                    {credentials.length === 0 ? (
                        <p className="mt-2 text-sm text-slate-600">Nenhuma credencial vinculada a este caso.</p>
                    ) : (
                        <ul className="mt-2 divide-y divide-slate-100">
                            {credentials.map((credential) => (
                                <li key={credential.id} className="py-2 text-sm">
                                    <div className="flex items-center justify-between gap-2">
                                        <span className="font-medium text-slate-900">
                                            {credential.portal_name}
                                            {credential.court_ref && (
                                                <span className="ml-1 text-xs text-slate-500">
                                                    ({credential.court_ref})
                                                </span>
                                            )}
                                        </span>
                                    </div>
                                    <CredentialReveal
                                        credentialId={credential.id}
                                        portalName={credential.portal_name}
                                    />
                                </li>
                            ))}
                        </ul>
                    )}
                    <Link
                        href="/erp/juridico/cofre"
                        className="mt-3 inline-block text-sm text-slate-700 underline underline-offset-2 hover:text-slate-900 focus-visible:outline-2 focus-visible:outline-slate-900"
                    >
                        Abrir o cofre
                    </Link>
                </div>
            )}
        </section>
    );
}
