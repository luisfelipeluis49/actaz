import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { lgpdText } from '../../../i18n/lgpd';
import { Badge, Button, buttonClasses, FormField, Input, Textarea } from '../../ui';
import { SectionCard } from '../AdmUi';
import type { LgpdContact, LgpdRequestDetail } from './types';

/** Action sections of an LGPD request: identity, export, correction, consent revocation, response. */

type Request = { request: LgpdRequestDetail };

type Poster = { post: (url: string, options: { preserveScroll: boolean }) => void };

/** Submit handler posting one action form (each carries the optimistic-lock revision). */
function submitTo(form: Poster, request: LgpdRequestDetail, path: string) {
    return (e: FormEvent) => {
        e.preventDefault();
        form.post(`/adm/lgpd/${request.id}/${path}`, { preserveScroll: true });
    };
}

export function VerifySection({ request }: Request) {
    const form = useForm({ expected_revision: request.revision, method: '' });
    const submit = submitTo(form, request, 'verificar-identidade');
    return (
        <section className="rounded-card border border-border bg-warning-subtle p-5 text-warning-emphasis">
            <h2 className="font-serif text-xl">Verificação de identidade pendente</h2>
            <p className="mt-1 text-sm">
                Registre como a identidade do titular foi confirmada antes de liberar exportações, correções ou
                eliminações.
            </p>
            <form onSubmit={submit} className="mt-3 flex flex-wrap items-end gap-3">
                <div className="min-w-0 flex-1 basis-60">
                    <FormField id="verify-method" label="Meio de confirmação" required>
                        <Input
                            value={form.data.method}
                            onChange={(e) => form.setData('method', e.target.value)}
                            placeholder="Ex.: Conferência de RG/CPF por videochamada ou e-mail cadastrado"
                        />
                    </FormField>
                </div>
                <Button type="submit" loading={form.processing}>
                    Confirmar identidade
                </Button>
            </form>
        </section>
    );
}

export function ExportSection({ request }: Request) {
    const form = useForm({ expected_revision: request.revision });
    const submit = submitTo(form, request, 'exportar');
    const ready = request.export_status === 'ready';
    return (
        <SectionCard
            title="Pacote de exportação (JSON + resumo)"
            description="Armazenado criptografado no Cofre com validade de 7 dias. Processos em segredo de justiça, credenciais e notas privilegiadas são excluídos automaticamente."
        >
            <div className="flex flex-wrap items-center gap-3">
                {request.export_status && (
                    <Badge>{lgpdText.exportStatuses[request.export_status] ?? request.export_status}</Badge>
                )}
                <form onSubmit={submit}>
                    <Button type="submit" loading={form.processing}>
                        {ready ? 'Gerar novo pacote' : 'Gerar pacote ZIP'}
                    </Button>
                </form>
                {ready && (
                    <a href={`/adm/lgpd/${request.id}/exportar/download`} className={buttonClasses('secondary')}>
                        Baixar pacote (ZIP)
                    </a>
                )}
            </div>
        </SectionCard>
    );
}

export function CorrectionSection({ request, contact }: Request & { contact: LgpdContact | null }) {
    const form = useForm({
        expected_revision: request.revision,
        name: contact?.name ?? '',
        email: contact?.email ?? '',
        phone: '',
        note: '',
    });
    const submit = submitTo(form, request, 'correcao');
    return (
        <SectionCard title="Aplicar correção cadastral">
            <form onSubmit={submit} className="grid gap-3 sm:grid-cols-3">
                <Input
                    aria-label="Nome"
                    placeholder="Nome"
                    value={form.data.name}
                    onChange={(e) => form.setData('name', e.target.value)}
                />
                <Input
                    aria-label="E-mail"
                    type="email"
                    placeholder="E-mail"
                    value={form.data.email}
                    onChange={(e) => form.setData('email', e.target.value)}
                />
                <Input
                    aria-label="Telefone"
                    placeholder="Telefone"
                    value={form.data.phone}
                    onChange={(e) => form.setData('phone', e.target.value)}
                />
                <div className="flex justify-end sm:col-span-3">
                    <Button type="submit" loading={form.processing}>
                        Salvar correção e gerar tarefa
                    </Button>
                </div>
            </form>
        </SectionCard>
    );
}

export function RevokeSection({ request }: Request) {
    const form = useForm({ expected_revision: request.revision });
    const submit = submitTo(form, request, 'revogar-consentimento');
    return (
        <SectionCard title="Revogação multicanal de consentimento">
            <form onSubmit={submit}>
                <Button type="submit" loading={form.processing}>
                    Revogar consentimentos ativos em todos os canais
                </Button>
            </form>
        </SectionCard>
    );
}

export function ResponseSection({ request }: Request) {
    const form = useForm({ expected_revision: request.revision, response_text: request.response_text });
    const submit = submitTo(form, request, 'resposta');
    const hint =
        request.channel === 'client_portal'
            ? 'Será exibida diretamente na caixa do Portal do Cliente.'
            : 'Registre a resposta final para envio manual ao titular.';
    return (
        <SectionCard title="Resposta ao titular" description={hint}>
            <form onSubmit={submit} className="space-y-3">
                <Textarea
                    aria-label="Resposta ao titular"
                    rows={4}
                    value={form.data.response_text}
                    onChange={(e) => form.setData('response_text', e.target.value)}
                    required
                />
                <Button type="submit" loading={form.processing}>
                    Registrar e enviar resposta
                </Button>
            </form>
        </SectionCard>
    );
}
