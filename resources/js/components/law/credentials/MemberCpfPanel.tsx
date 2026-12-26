import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { CREDENTIALS_BASE, credentialsText } from '../../../i18n/filingCredentials';
import {
    Badge,
    Button,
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
import { SectionCard } from '../../deadlines/surface';
import type { MemberCpfView } from './types';

const t = credentialsText.memberCpf;

function MemberCpfForm({ members }: { members: MemberCpfView[] }) {
    const form = useForm({ user_id: '', cpf: '' });
    form.transform((data) => ({ user_id: data.user_id ? Number(data.user_id) : null, cpf: data.cpf.trim() }));
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${CREDENTIALS_BASE}/cpf`, { preserveScroll: true, onSuccess: () => form.reset() });
    };
    return (
        <form onSubmit={submit} noValidate className="space-y-4" data-cred="member-cpf-form">
            <FormField id="member-cpf-user" label={t.member} required error={form.errors.user_id}>
                <Select
                    name="user_id"
                    value={form.data.user_id}
                    placeholder={t.memberPlaceholder}
                    options={members.map((m) => ({ value: String(m.user_id), label: m.name }))}
                    onChange={(e) => form.setData('user_id', e.target.value)}
                />
            </FormField>
            <FormField id="member-cpf-number" label={t.cpf} hint={t.cpfHint} required error={form.errors.cpf}>
                <Input
                    name="cpf"
                    inputMode="numeric"
                    autoComplete="off"
                    maxLength={14}
                    value={form.data.cpf}
                    onChange={(e) => form.setData('cpf', e.target.value)}
                />
            </FormField>
            <Button type="submit" variant="secondary" disabled={form.processing}>
                {t.submit}
            </Button>
        </form>
    );
}

function MemberCpfTable({ members }: { members: MemberCpfView[] }) {
    return (
        <Table caption={t.caption} captionHidden>
            <TableHead>
                <TableRow>
                    <TableHeaderCell>{t.member}</TableHeaderCell>
                    <TableHeaderCell>{t.recorded}</TableHeaderCell>
                </TableRow>
            </TableHead>
            <TableBody>
                {members.map((member) => (
                    <TableRow key={member.user_id} data-member-cpf={member.user_id}>
                        <TableCell>{member.name}</TableCell>
                        <TableCell className="tabular-nums">
                            {member.cpf_masked ?? <Badge tone="warning">{t.missing}</Badge>}{' '}
                            {member.cpf_unreadable && <Badge tone="warning">{t.unreadable}</Badge>}
                        </TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

/** Administrators only: whose certificate each member may store. */
export default function MemberCpfPanel({ members }: { members: MemberCpfView[] }) {
    return (
        <SectionCard id="cred-member-cpf" title={t.title} description={t.description}>
            <div className="grid gap-6 lg:grid-cols-2">
                <MemberCpfForm members={members} />
                <MemberCpfTable members={members} />
            </div>
        </SectionCard>
    );
}
