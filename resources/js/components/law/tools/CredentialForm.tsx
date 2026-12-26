import { Form } from '@inertiajs/react';

import { Button, FormField, Input, Select, Textarea } from '../../ui';

export interface CredentialRow {
    id: number;
    portal_name: string;
    court_ref: string | null;
    legal_case_id: number | null;
    case_title: string | null;
    holder_user_id: number | null;
    holder_name: string | null;
    created_by_name: string | null;
    is_unreadable: boolean;
    updated_at: string;
}

export type CredentialOptions = {
    cases: { id: number; title: string }[];
    /** Active members, for the holder select (#105). */
    members: { id: number; title: string }[];
};

type Errors = Record<string, string | undefined>;
type FieldsProps = { prefix: string; credential: CredentialRow | null; errors: Errors };

function TextField(props: {
    prefix: string;
    name: string;
    label: string;
    error?: string;
    type?: string;
    defaultValue?: string;
    hint?: string;
    required?: boolean;
}) {
    const { type = 'text' } = props;
    return (
        <FormField
            id={`${props.prefix}-${props.name}`}
            label={props.label}
            hint={props.hint}
            error={props.error}
            required={props.required}
        >
            <Input
                name={props.name}
                type={type}
                defaultValue={props.defaultValue}
                autoComplete={type === 'password' ? 'new-password' : 'off'}
                required={false}
            />
        </FormField>
    );
}

function PortalFields({ prefix, credential, errors }: FieldsProps) {
    return (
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
        </>
    );
}

function LinkFields({ prefix, credential, errors, options }: FieldsProps & { options: CredentialOptions }) {
    return (
        <>
            <FormField id={`${prefix}-legal_case_id`} label="Processo" error={errors.legal_case_id}>
                <Select
                    name="legal_case_id"
                    defaultValue={credential?.legal_case_id ?? ''}
                    placeholder="Credencial geral do escritório"
                    options={options.cases.map((c) => ({ value: String(c.id), label: c.title }))}
                />
            </FormField>
            <FormField
                id={`${prefix}-holder_user_id`}
                label="Titular do login"
                error={errors.holder_user_id}
                hint="Login pessoal de um membro: é excluído quando ele deixa o escritório (LGPD)."
            >
                <Select
                    name="holder_user_id"
                    defaultValue={credential?.holder_user_id ?? ''}
                    placeholder="Login do escritório"
                    options={options.members.map((m) => ({ value: String(m.id), label: m.title }))}
                />
            </FormField>
        </>
    );
}

function SecretFields({ prefix, credential, errors }: FieldsProps) {
    return (
        <>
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
        </>
    );
}

function NotesField({ prefix, credential, errors }: FieldsProps) {
    return (
        <div className="md:col-span-2">
            <FormField
                id={`${prefix}-portal_notes`}
                label="Observações"
                error={errors.portal_notes}
                hint={credential ? 'Deixe em branco para manter as observações atuais.' : undefined}
            >
                <Textarea name="portal_notes" rows={3} />
            </FormField>
            {credential && (
                <label className="mt-2 flex items-center gap-2 text-sm text-foreground">
                    <input
                        type="checkbox"
                        name="portal_clear_notes"
                        value="1"
                        className="ax-focus-ring size-4 accent-primary"
                    />
                    Remover observações
                </label>
            )}
        </div>
    );
}

/** Create or edit form. Login and notes are never prefilled: the page never receives them. */
export function CredentialForm(props: {
    credential: CredentialRow | null;
    options: CredentialOptions;
    onDone?: () => void;
}) {
    const { credential, onDone } = props;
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
                    <PortalFields prefix={prefix} credential={credential} errors={errors} />
                    <LinkFields prefix={prefix} credential={credential} errors={errors} options={props.options} />
                    <SecretFields prefix={prefix} credential={credential} errors={errors} />
                    <NotesField prefix={prefix} credential={credential} errors={errors} />
                    <div className="flex gap-2 md:col-span-2">
                        <Button type="submit" disabled={processing}>
                            {processing ? 'Salvando…' : 'Salvar no cofre'}
                        </Button>
                        {onDone && credential && (
                            <Button variant="secondary" onClick={onDone}>
                                Cancelar
                            </Button>
                        )}
                    </div>
                </>
            )}
        </Form>
    );
}
