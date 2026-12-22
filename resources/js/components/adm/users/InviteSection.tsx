import { Form } from '@inertiajs/react';

import {
    Button,
    FormField,
    Input,
    Section,
    Select,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import FormFromButton, { FormEnd } from '../../law/cases/FormFromButton';
import { dangerOutline } from '../AdmUi';
import { useGuardedVisit } from '../useGuardedVisit';
import { cancelInvite, formatDatePtBr, type MemberRow, type ProfileOption, resendInvite } from './model';

function InviteFields({ profiles, errors }: { profiles: ProfileOption[]; errors: Record<string, string> }) {
    return (
        <div className="grid gap-4 sm:grid-cols-3">
            <FormField id="invite-name" label="Nome" error={errors.name} required>
                <Input name="name" type="text" />
            </FormField>
            <FormField id="invite-email" label="E-mail" error={errors.email} required>
                <Input name="email" type="email" />
            </FormField>
            <FormField id="invite-profile" label="Perfil de acesso">
                <Select
                    name="profile_id"
                    defaultValue={profiles[1]?.id ?? profiles[0]?.id}
                    options={profiles.map((p) => ({ value: String(p.id), label: p.label_pt }))}
                />
            </FormField>
        </div>
    );
}

/** "Convidar membro": the button becomes the form with name, e-mail and access profile. */
export function InviteForm({ profiles }: { profiles: ProfileOption[] }) {
    return (
        <FormFromButton
            button="Convidar membro"
            variant="primary"
            form={(close) => (
                <Form method="post" action="/adm/users/convites" onSuccess={close} className="space-y-4">
                    {({ processing, errors }) => (
                        <>
                            <InviteFields profiles={profiles} errors={errors} />
                            <FormEnd onCancel={close}>
                                <Button type="submit" size="sm" loading={processing}>
                                    Enviar convite
                                </Button>
                            </FormEnd>
                        </>
                    )}
                </Form>
            )}
        />
    );
}

function InviteRow({ invite }: { invite: MemberRow }) {
    const { submitting, run } = useGuardedVisit();
    return (
        <TableRow>
            <TableCell className="font-medium">{invite.name}</TableCell>
            <TableCell className="text-foreground-muted">{invite.email}</TableCell>
            <TableCell className="text-foreground-muted">{invite.profile_label}</TableCell>
            <TableCell className="text-foreground-muted tabular-nums">
                {formatDatePtBr(invite.invite_expires_at)}
            </TableCell>
            <TableCell className="text-right">
                <div className="inline-flex gap-2">
                    <Button
                        variant="secondary"
                        size="sm"
                        aria-disabled={submitting}
                        onClick={() => run((done) => resendInvite(invite, done))}
                    >
                        Reenviar
                    </Button>
                    <button
                        type="button"
                        aria-disabled={submitting}
                        onClick={() => run((done) => cancelInvite(invite, done))}
                        className={dangerOutline}
                    >
                        Cancelar
                    </button>
                </div>
            </TableCell>
        </TableRow>
    );
}

/** Invitations not yet accepted, with resend and cancel. */
export function PendingInvites({ invites }: { invites: MemberRow[] }) {
    return (
        <Section title="Convites pendentes" variant="plain">
            <Table caption="Convites pendentes" captionHidden>
                <TableHead>
                    <tr>
                        <TableHeaderCell>Nome</TableHeaderCell>
                        <TableHeaderCell>E-mail</TableHeaderCell>
                        <TableHeaderCell>Perfil</TableHeaderCell>
                        <TableHeaderCell>Expira em</TableHeaderCell>
                        <TableHeaderCell className="text-right">Ações</TableHeaderCell>
                    </tr>
                </TableHead>
                <TableBody>
                    {invites.map((invite) => (
                        <InviteRow key={invite.id} invite={invite} />
                    ))}
                </TableBody>
            </Table>
        </Section>
    );
}
