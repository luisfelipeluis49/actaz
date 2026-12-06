import { Form, Head } from '@inertiajs/react';

interface Props {
    token: string;
    valid: boolean;
    firm_name: string | null;
    masked_email: string | null;
    is_existing_user: boolean;
    logged_in_as_invitee: boolean;
}

export default function AcceptInvite({
    token,
    valid,
    firm_name,
    masked_email,
    is_existing_user,
    logged_in_as_invitee,
}: Props) {
    return (
        <main className="mx-auto flex min-h-screen max-w-md flex-col justify-center px-6 py-12">
            <Head title="Aceitar Convite — ActaZ" />

            <div className="rounded-xl border border-slate-200 bg-white p-6 shadow-sm">
                <h1 className="text-xl font-semibold text-slate-900">Convite para a equipe</h1>

                {!valid ? (
                    <p role="alert" className="mt-4 text-sm text-red-800">
                        Este convite é inválido ou já expirou. Solicite um novo envio ao administrador do escritório.
                    </p>
                ) : (
                    <>
                        <p className="mt-2 text-sm text-slate-700">
                            Você foi convidado para acessar o escritório <strong>{firm_name}</strong> ({masked_email}).
                        </p>

                        <Form method="post" action={`/convites/${token}`} className="mt-6 grid gap-4">
                            {({ processing, errors }) => (
                                <>
                                    {is_existing_user ? (
                                        logged_in_as_invitee ? (
                                            <p className="text-sm text-slate-700">
                                                Você já está autenticado com a conta convidada. Confirme para vincular
                                                este escritório ao seu acesso.
                                            </p>
                                        ) : (
                                            <div>
                                                <label
                                                    htmlFor="invite-current-password"
                                                    className="block text-sm font-medium text-slate-800"
                                                >
                                                    Senha atual da sua conta
                                                </label>
                                                <input
                                                    id="invite-current-password"
                                                    name="current_password"
                                                    type="password"
                                                    required
                                                    className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                                />
                                                {errors.current_password && (
                                                    <p role="alert" className="mt-1 text-xs text-red-800">
                                                        {errors.current_password}
                                                    </p>
                                                )}
                                            </div>
                                        )
                                    ) : (
                                        <>
                                            <div>
                                                <label
                                                    htmlFor="invite-name"
                                                    className="block text-sm font-medium text-slate-800"
                                                >
                                                    Nome completo
                                                </label>
                                                <input
                                                    id="invite-name"
                                                    name="name"
                                                    type="text"
                                                    className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                                />
                                                {errors.name && (
                                                    <p role="alert" className="mt-1 text-xs text-red-800">
                                                        {errors.name}
                                                    </p>
                                                )}
                                            </div>

                                            <div>
                                                <label
                                                    htmlFor="invite-password"
                                                    className="block text-sm font-medium text-slate-800"
                                                >
                                                    Defina sua senha
                                                </label>
                                                <input
                                                    id="invite-password"
                                                    name="password"
                                                    type="password"
                                                    required
                                                    className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                                />
                                                {errors.password && (
                                                    <p role="alert" className="mt-1 text-xs text-red-800">
                                                        {errors.password}
                                                    </p>
                                                )}
                                            </div>

                                            <div>
                                                <label
                                                    htmlFor="invite-password-confirm"
                                                    className="block text-sm font-medium text-slate-800"
                                                >
                                                    Confirme a senha
                                                </label>
                                                <input
                                                    id="invite-password-confirm"
                                                    name="password_confirmation"
                                                    type="password"
                                                    required
                                                    className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                                />
                                            </div>
                                        </>
                                    )}

                                    {errors.token && (
                                        <p role="alert" className="text-xs text-red-800">
                                            {errors.token}
                                        </p>
                                    )}

                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800"
                                    >
                                        Aceitar convite e entrar
                                    </button>
                                </>
                            )}
                        </Form>
                    </>
                )}
            </div>
        </main>
    );
}
