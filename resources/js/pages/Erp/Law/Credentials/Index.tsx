import { Form, Head, router, usePage } from '@inertiajs/react';
import { useState } from 'react';
import CredentialReveal from '../../../../components/law/CredentialReveal';
import { formatTimestampBR } from '../../../../i18n/cases';
import ErpLayout from '../../../../layouts/ErpLayout';

interface CredentialRow {
    id: number;
    portal_name: string;
    court_ref: string | null;
    legal_case_id: number | null;
    case_title: string | null;
    holder_user_id: number | null;
    holder_name: string | null;
    created_by_name: string | null;
    updated_at: string;
}

interface Props {
    firm: { id: number; name: string };
    credentials: CredentialRow[];
    cases: { id: number; title: string }[];
    /** Active members, for the holder select (#105). */
    members: { id: number; title: string }[];
    can_manage: boolean;
}

const controlClass =
    'w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm focus:outline-none focus-visible:ring-2 focus-visible:ring-slate-900 aria-[invalid=true]:border-red-500';
const buttonClass =
    'rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs text-slate-700 hover:bg-slate-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900';

function TextField({
    prefix,
    name,
    label,
    error,
    type = 'text',
    defaultValue,
    hint,
    required,
}: {
    prefix: string;
    name: string;
    label: string;
    error?: string;
    type?: string;
    defaultValue?: string;
    hint?: string;
    required?: boolean;
}) {
    const id = `${prefix}-${name}`;
    const describedBy = [hint ? `${id}-hint` : null, error ? `${id}-error` : null].filter(Boolean).join(' ');
    return (
        <div>
            <label htmlFor={id} className="mb-1 block text-sm font-medium text-slate-700">
                {label}
                {required && (
                    <span className="text-red-600" aria-hidden="true">
                        {' '}
                        *
                    </span>
                )}
            </label>
            <input
                id={id}
                name={name}
                type={type}
                defaultValue={defaultValue}
                autoComplete={type === 'password' ? 'new-password' : 'off'}
                aria-invalid={Boolean(error)}
                aria-describedby={describedBy || undefined}
                className={controlClass}
            />
            {hint && (
                <p id={`${id}-hint`} className="mt-1 text-xs text-slate-500">
                    {hint}
                </p>
            )}
            {error && (
                <p id={`${id}-error`} className="mt-1 text-xs text-red-600">
                    {error}
                </p>
            )}
        </div>
    );
}

/** Create or edit form. Login and notes are never prefilled: the page never receives them. */
function CredentialForm({
    credential,
    cases,
    members,
    onDone,
}: {
    credential: CredentialRow | null;
    cases: Props['cases'];
    members: Props['members'];
    onDone?: () => void;
}) {
    const prefix = credential ? `credential-${credential.id}` : 'credential-new';
    return (
        <Form
            action={credential ? `/erp/juridico/cofre/${credential.id}` : '/erp/juridico/cofre'}
            method={credential ? 'put' : 'post'}
            options={{ preserveScroll: true }}
            onSuccess={onDone}
            resetOnSuccess
            className="grid gap-4 md:grid-cols-2"
            noValidate
        >
            {({ errors, processing }) => (
                <>
                    <TextField
                        prefix={prefix}
                        name="portal_name"
                        label="Portal"
                        defaultValue={credential?.portal_name}
                        error={errors.portal_name}
                        hint="Ex.: e-SAJ TJSP, PJe TRT2, eproc TRF4."
                        required
                    />
                    <TextField
                        prefix={prefix}
                        name="court_ref"
                        label="Tribunal (J.TR)"
                        defaultValue={credential?.court_ref ?? ''}
                        error={errors.court_ref}
                        hint="Opcional. Ex.: 8.26 para o TJSP."
                    />
                    <div>
                        <label
                            htmlFor={`${prefix}-legal_case_id`}
                            className="mb-1 block text-sm font-medium text-slate-700"
                        >
                            Processo
                        </label>
                        <select
                            id={`${prefix}-legal_case_id`}
                            name="legal_case_id"
                            defaultValue={credential?.legal_case_id ?? ''}
                            aria-invalid={Boolean(errors.legal_case_id)}
                            aria-describedby={errors.legal_case_id ? `${prefix}-legal_case_id-error` : undefined}
                            className={controlClass}
                        >
                            <option value="">Credencial geral do escritório</option>
                            {cases.map((c) => (
                                <option key={c.id} value={c.id}>
                                    {c.title}
                                </option>
                            ))}
                        </select>
                        {errors.legal_case_id && (
                            <p id={`${prefix}-legal_case_id-error`} className="mt-1 text-xs text-red-600">
                                {errors.legal_case_id}
                            </p>
                        )}
                    </div>
                    <div>
                        <label
                            htmlFor={`${prefix}-holder_user_id`}
                            className="mb-1 block text-sm font-medium text-slate-700"
                        >
                            Titular do login
                        </label>
                        <select
                            id={`${prefix}-holder_user_id`}
                            name="holder_user_id"
                            defaultValue={credential?.holder_user_id ?? ''}
                            aria-invalid={Boolean(errors.holder_user_id)}
                            aria-describedby={
                                errors.holder_user_id
                                    ? `${prefix}-holder_user_id-hint ${prefix}-holder_user_id-error`
                                    : `${prefix}-holder_user_id-hint`
                            }
                            className={controlClass}
                        >
                            <option value="">Login do escritório</option>
                            {members.map((m) => (
                                <option key={m.id} value={m.id}>
                                    {m.title}
                                </option>
                            ))}
                        </select>
                        <p id={`${prefix}-holder_user_id-hint`} className="mt-1 text-xs text-slate-500">
                            Login pessoal de um membro: é excluído quando ele deixa o escritório (LGPD).
                        </p>
                        {errors.holder_user_id && (
                            <p id={`${prefix}-holder_user_id-error`} className="mt-1 text-xs text-red-600">
                                {errors.holder_user_id}
                            </p>
                        )}
                    </div>
                    <TextField
                        prefix={prefix}
                        name="portal_login"
                        label="Login"
                        error={errors.portal_login}
                        hint={credential ? 'Deixe em branco para manter o login atual.' : undefined}
                        required={!credential}
                    />
                    <TextField
                        prefix={prefix}
                        name="portal_password"
                        label="Senha"
                        type="password"
                        error={errors.portal_password}
                        hint={credential ? 'Deixe em branco para manter a senha atual.' : undefined}
                        required={!credential}
                    />
                    <div className="md:col-span-2">
                        <label
                            htmlFor={`${prefix}-portal_notes`}
                            className="mb-1 block text-sm font-medium text-slate-700"
                        >
                            Observações
                        </label>
                        <textarea
                            id={`${prefix}-portal_notes`}
                            name="portal_notes"
                            rows={3}
                            aria-invalid={Boolean(errors.portal_notes)}
                            aria-describedby={
                                [
                                    credential ? `${prefix}-portal_notes-hint` : null,
                                    errors.portal_notes ? `${prefix}-portal_notes-error` : null,
                                ]
                                    .filter(Boolean)
                                    .join(' ') || undefined
                            }
                            className={controlClass}
                        />
                        {credential && (
                            <p id={`${prefix}-portal_notes-hint`} className="mt-1 text-xs text-slate-500">
                                Deixe em branco para manter as observações atuais.
                            </p>
                        )}
                        {errors.portal_notes && (
                            <p id={`${prefix}-portal_notes-error`} className="mt-1 text-xs text-red-600">
                                {errors.portal_notes}
                            </p>
                        )}
                        {credential && (
                            <label className="mt-2 flex items-center gap-2 text-sm text-slate-700">
                                <input
                                    type="checkbox"
                                    name="portal_clear_notes"
                                    value="1"
                                    className="h-4 w-4 rounded border-slate-300 focus-visible:ring-2 focus-visible:ring-slate-900"
                                />
                                Remover observações
                            </label>
                        )}
                    </div>
                    <div className="flex gap-2 md:col-span-2">
                        <button
                            type="submit"
                            disabled={processing}
                            className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-slate-900 disabled:opacity-50"
                        >
                            {processing ? 'Salvando…' : 'Salvar no cofre'}
                        </button>
                        {onDone && credential && (
                            <button type="button" onClick={onDone} className={buttonClass}>
                                Cancelar
                            </button>
                        )}
                    </div>
                </>
            )}
        </Form>
    );
}

/** Jurídico > Cofre: court portal credentials, encrypted at rest and revealed on demand (#28). */
export default function CredentialsIndex({ firm, credentials, cases, members, can_manage }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const toast = typeof status === 'string' ? status : null;
    const [editing, setEditing] = useState<number | null>(null);

    return (
        <ErpLayout firmName={firm.name} title="Cofre de credenciais">
            <Head title="Cofre de credenciais — ActaZ" />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}

            <p className="mb-6 max-w-3xl text-sm text-slate-600">
                Logins e senhas de portais dos tribunais ficam criptografados. Para ver uma credencial, confirme sua
                senha; cada consulta fica registrada no histórico, sem o conteúdo. Credenciais de processos em segredo
                de justiça só aparecem para os membros autorizados.
            </p>

            <section
                aria-labelledby="credentials-list"
                className="mb-6 rounded-xl border border-slate-200 bg-white p-6"
            >
                <h2 id="credentials-list" className="mb-4 text-base font-semibold text-slate-900">
                    Credenciais
                </h2>
                {credentials.length === 0 ? (
                    <p className="text-sm text-slate-600">Nenhuma credencial cadastrada.</p>
                ) : (
                    <ul className="divide-y divide-slate-100">
                        {credentials.map((credential) => (
                            <li key={credential.id} className="py-3 text-sm">
                                <div className="flex flex-wrap items-start justify-between gap-2">
                                    <div>
                                        <p className="font-medium text-slate-900">
                                            {credential.portal_name}
                                            {credential.court_ref && (
                                                <span className="ml-1 text-xs text-slate-500">
                                                    ({credential.court_ref})
                                                </span>
                                            )}
                                        </p>
                                        <p className="text-xs text-slate-500">
                                            {credential.case_title ?? 'Credencial geral do escritório'}
                                            {' · '}
                                            Atualizada em {formatTimestampBR(credential.updated_at)}
                                            {credential.created_by_name ? ` · por ${credential.created_by_name}` : ''}
                                            {credential.holder_name ? ` · titular: ${credential.holder_name}` : ''}
                                        </p>
                                    </div>
                                    {can_manage && (
                                        <div className="flex gap-2">
                                            <button
                                                type="button"
                                                className={buttonClass}
                                                onClick={() =>
                                                    setEditing(editing === credential.id ? null : credential.id)
                                                }
                                                aria-expanded={editing === credential.id}
                                            >
                                                Editar
                                            </button>
                                            <button
                                                type="button"
                                                className={buttonClass}
                                                onClick={() => {
                                                    if (
                                                        window.confirm(
                                                            `Excluir a credencial de ${credential.portal_name}?`,
                                                        )
                                                    ) {
                                                        router.delete(`/erp/juridico/cofre/${credential.id}`);
                                                    }
                                                }}
                                            >
                                                Excluir
                                            </button>
                                        </div>
                                    )}
                                </div>
                                <CredentialReveal credentialId={credential.id} portalName={credential.portal_name} />
                                {editing === credential.id && (
                                    <div className="mt-3 rounded-lg border border-slate-200 p-4">
                                        <CredentialForm
                                            credential={credential}
                                            cases={cases}
                                            members={members}
                                            onDone={() => setEditing(null)}
                                        />
                                    </div>
                                )}
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            {can_manage && (
                <section aria-labelledby="credentials-new" className="rounded-xl border border-slate-200 bg-white p-6">
                    <h2 id="credentials-new" className="mb-4 text-base font-semibold text-slate-900">
                        Nova credencial
                    </h2>
                    <CredentialForm credential={null} cases={cases} members={members} />
                </section>
            )}
        </ErpLayout>
    );
}
