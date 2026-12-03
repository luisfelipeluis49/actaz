import { Form, Link, router } from '@inertiajs/react';
import { useState } from 'react';
import { formatIsoDateBR, formatTimestampBR } from '../../i18n/cases';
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
    /** Lifting the secrecy (#105): the decision's date, once recorded. */
    secrecy_lifted_on: string | null;
    can_lift_secrecy: boolean;
    can_handle_erasure: boolean;
    /** Last day of the 5-year retention period, once the case was finally archived. */
    retention_until: string | null;
}

/** The question asked before a case whose secrecy was lifted becomes visible to the whole firm (#81 F6). */
export const RELEASE_QUESTION = 'Deseja liberar este processo para todo o escritório?';

const fieldClass =
    'w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-sm focus:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 aria-[invalid=true]:border-red-500';
const primaryButtonClass =
    'rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-medium text-white hover:bg-slate-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900 disabled:opacity-50';
const secondaryButtonClass =
    'rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-800 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900';

/** Records the lifting (date and decision), then asks before releasing the case to the firm (#105). */
function SecrecyLifting({ caseId, liftedOn }: { caseId: number; liftedOn: string | null }) {
    const [confirming, setConfirming] = useState(false);

    if (liftedOn) {
        return (
            <div className="mt-3 rounded-lg border border-sky-200 bg-sky-50/60 p-3">
                <p className="text-xs text-slate-700">
                    Sigilo levantado por decisão de {formatIsoDateBR(liftedOn)}. O processo continua visível só para os
                    membros autorizados e os administradores até ser liberado.
                </p>
                {confirming ? (
                    <div role="alertdialog" aria-labelledby="case-release-question" className="mt-2">
                        <p id="case-release-question" className="text-sm font-medium text-slate-900">
                            {RELEASE_QUESTION}
                        </p>
                        <div className="mt-2 flex gap-2">
                            <button
                                type="button"
                                autoFocus
                                className={primaryButtonClass}
                                onClick={() =>
                                    router.post(
                                        `/erp/juridico/cases/${caseId}/liberacao`,
                                        { confirm: true },
                                        { preserveScroll: true },
                                    )
                                }
                            >
                                Sim, liberar
                            </button>
                            <button type="button" className={secondaryButtonClass} onClick={() => setConfirming(false)}>
                                Cancelar
                            </button>
                        </div>
                    </div>
                ) : (
                    <button
                        type="button"
                        className={`mt-2 ${secondaryButtonClass}`}
                        onClick={() => setConfirming(true)}
                    >
                        Liberar para o escritório
                    </button>
                )}
            </div>
        );
    }

    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/levantamento-sigilo`}
            method="post"
            options={{ preserveScroll: true }}
            className="mt-3 grid gap-2 rounded-lg border border-slate-200 p-3"
        >
            {({ errors, processing }) => (
                <>
                    <h3 className="text-xs font-medium uppercase tracking-wider text-slate-500">Levantar o sigilo</h3>
                    <p id="case-lift-hint" className="text-xs text-slate-600">
                        Registre a decisão que levantou o segredo de justiça. Depois disso, você ainda precisará
                        confirmar a liberação do processo para o escritório.
                    </p>
                    <div>
                        <label htmlFor="case-lift-lifted_on" className="mb-1 block text-xs font-medium text-slate-700">
                            Data da decisão
                        </label>
                        <input
                            id="case-lift-lifted_on"
                            name="lifted_on"
                            type="date"
                            required
                            aria-invalid={Boolean(errors.lifted_on)}
                            aria-describedby={errors.lifted_on ? 'case-lift-lifted_on-error' : 'case-lift-hint'}
                            className={fieldClass}
                        />
                        {errors.lifted_on && (
                            <p id="case-lift-lifted_on-error" className="mt-1 text-xs text-red-600">
                                {errors.lifted_on}
                            </p>
                        )}
                    </div>
                    <div>
                        <label htmlFor="case-lift-decision" className="mb-1 block text-xs font-medium text-slate-700">
                            Decisão
                        </label>
                        <textarea
                            id="case-lift-decision"
                            name="decision"
                            rows={3}
                            required
                            maxLength={2000}
                            aria-invalid={Boolean(errors.decision)}
                            aria-describedby={errors.decision ? 'case-lift-decision-error' : undefined}
                            className={fieldClass}
                        />
                        {errors.decision && (
                            <p id="case-lift-decision-error" className="mt-1 text-xs text-red-600">
                                {errors.decision}
                            </p>
                        )}
                    </div>
                    <div>
                        <button type="submit" disabled={processing} className={primaryButtonClass}>
                            Registrar levantamento
                        </button>
                    </div>
                </>
            )}
        </Form>
    );
}

/** A data subject's erasure request on the case's data (LGPD, #105). */
function ErasureRequest({ caseId, retentionUntil }: { caseId: number; retentionUntil: string | null }) {
    return (
        <div className="mt-6">
            <h3 className="text-xs font-medium uppercase tracking-wider text-slate-500">
                Pedido de eliminação de dados (LGPD)
            </h3>
            <p id="case-erasure-hint" className="mt-2 text-xs text-slate-600">
                {retentionUntil
                    ? `Os dados do processo são conservados até ${formatIsoDateBR(retentionUntil)} (5 anos após o arquivamento definitivo) para o exercício regular de direitos (LGPD, art. 7º, VI). Pedidos recebidos antes disso são recusados, e a recusa fica registrada.`
                    : 'Enquanto o processo não for arquivado definitivamente, os dados são conservados para o exercício regular de direitos (LGPD, art. 7º, VI); o prazo de 5 anos começa no arquivamento. Pedidos de eliminação são recusados, e a recusa fica registrada.'}
            </p>
            <Form
                action={`/erp/juridico/cases/${caseId}/pedidos-eliminacao`}
                method="post"
                options={{ preserveScroll: true }}
                className="mt-2 flex flex-wrap items-end gap-2"
            >
                {({ errors, processing }) => (
                    <>
                        <div>
                            <label
                                htmlFor="case-erasure-received_on"
                                className="mb-1 block text-xs font-medium text-slate-700"
                            >
                                Data de recebimento do pedido
                            </label>
                            <input
                                id="case-erasure-received_on"
                                name="received_on"
                                type="date"
                                required
                                aria-invalid={Boolean(errors.received_on)}
                                aria-describedby={
                                    errors.received_on
                                        ? 'case-erasure-hint case-erasure-received_on-error'
                                        : 'case-erasure-hint'
                                }
                                className={fieldClass}
                            />
                        </div>
                        <button type="submit" disabled={processing} className={primaryButtonClass}>
                            Registrar pedido
                        </button>
                        {errors.received_on && (
                            <p id="case-erasure-received_on-error" className="w-full text-xs text-red-600">
                                {errors.received_on}
                            </p>
                        )}
                    </>
                )}
            </Form>
        </div>
    );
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
        secrecy_lifted_on,
        can_lift_secrecy,
        can_handle_erasure,
        retention_until,
    } = confidentiality;
    if (!is_sealed && !can_view_credentials && !can_handle_erasure && !secrecy_lifted_on) {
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
                    {can_lift_secrecy && <SecrecyLifting caseId={caseId} liftedOn={secrecy_lifted_on} />}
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

            {!is_sealed && secrecy_lifted_on && (
                <p className="mb-6 text-sm text-slate-600">
                    Segredo de justiça levantado por decisão de {formatIsoDateBR(secrecy_lifted_on)}; processo liberado
                    para o escritório.
                </p>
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

            {can_handle_erasure && <ErasureRequest caseId={caseId} retentionUntil={retention_until} />}
        </section>
    );
}
