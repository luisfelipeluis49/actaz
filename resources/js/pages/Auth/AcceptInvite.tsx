import { Form, Head } from '@inertiajs/react';

import { AuthCard, FormAlert } from '../../components/erp/StandaloneShell';
import { Button, FormField, Input } from '../../components/ui';

interface Props {
    token: string;
    valid: boolean;
    firm_name: string | null;
    masked_email: string | null;
    invitee_name: string | null;
    is_existing_user: boolean;
    logged_in_as_invitee: boolean;
}

type Errors = Record<string, string | undefined>;

function NewAccountFields({ errors, name }: { errors: Errors; name: string | null }) {
    return (
        <>
            <FormField id="invite-name" label="Nome completo" error={errors.name}>
                <Input name="name" type="text" autoComplete="name" defaultValue={name ?? ''} />
            </FormField>
            <FormField id="invite-password" label="Defina sua senha" error={errors.password}>
                <Input name="password" type="password" required />
            </FormField>
            <FormField id="invite-password-confirm" label="Confirme a senha">
                <Input name="password_confirmation" type="password" required />
            </FormField>
        </>
    );
}

function ExistingAccountFields({ errors, loggedIn }: { errors: Errors; loggedIn: boolean }) {
    if (loggedIn) {
        return (
            <p className="text-sm text-foreground">
                Você já está autenticado com a conta convidada. Confirme para vincular este escritório ao seu acesso.
            </p>
        );
    }
    return (
        <FormField id="invite-current-password" label="Senha atual da sua conta" error={errors.current_password}>
            <Input name="current_password" type="password" required />
        </FormField>
    );
}

function InviteForm({ token, is_existing_user, logged_in_as_invitee, invitee_name }: Props) {
    return (
        <Form method="post" action={`/convites/${token}`} className="mt-6 grid gap-4">
            {({ processing, errors }) => (
                <>
                    {is_existing_user ? (
                        <ExistingAccountFields errors={errors} loggedIn={logged_in_as_invitee} />
                    ) : (
                        <NewAccountFields errors={errors} name={invitee_name} />
                    )}
                    {errors.token && <FormAlert>{errors.token}</FormAlert>}
                    <Button type="submit" disabled={processing}>
                        Aceitar convite e entrar
                    </Button>
                </>
            )}
        </Form>
    );
}

export default function AcceptInvite(props: Props) {
    const { valid, firm_name, masked_email } = props;
    return (
        <AuthCard title="Convite para a equipe">
            <Head title="Aceitar Convite — ActaZ" />
            {!valid ? (
                <p role="alert" className="mt-4 text-sm font-medium text-danger">
                    Este convite é inválido ou já expirou. Solicite um novo envio ao administrador do escritório.
                </p>
            ) : (
                <>
                    <p className="mt-2 text-sm text-foreground">
                        Você foi convidado para acessar o escritório <strong>{firm_name}</strong> ({masked_email}).
                    </p>
                    <InviteForm {...props} />
                </>
            )}
        </AuthCard>
    );
}
