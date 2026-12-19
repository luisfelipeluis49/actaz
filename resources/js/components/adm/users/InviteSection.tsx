import { Form } from '@inertiajs/react';

import {
    Button,
    Card,
    CardContent,
    CardHeader,
    CardTitle,
    FormField,
    Input,
    Select,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { dangerOutline } from '../AdmUi';
import { cancelInvite, formatDatePtBr, type MemberRow, type ProfileOption, resendInvite } from './model';

/** "Convidar membro": name, e-mail and access profile. */
export function InviteForm({ profiles }: { profiles: ProfileOption[] }) {
    return (
        <Card as="section" className="mb-6">
            <CardHeader>
                <CardTitle as="h2">Convidar membro</CardTitle>
            </CardHeader>
            <CardContent>
                <Form method="post" action="/adm/users/convites" className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                    {({ processing, errors }) => (
                        <>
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
                            <div className="flex items-end">
                                <Button type="submit" loading={processing} className="w-full">
                                    Enviar convite
                                </Button>
                            </div>
                        </>
                    )}
                </Form>
            </CardContent>
        </Card>
    );
}

function InviteRow({ invite }: { invite: MemberRow }) {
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
                    <Button variant="secondary" size="sm" onClick={() => resendInvite(invite)}>
                        Reenviar
                    </Button>
                    <button type="button" onClick={() => cancelInvite(invite)} className={dangerOutline}>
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
        <section className="mb-6" aria-labelledby="pending-invites-heading">
            <h2 id="pending-invites-heading" className="mb-3 font-serif text-xl text-foreground">
                Convites pendentes
            </h2>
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
        </section>
    );
}
