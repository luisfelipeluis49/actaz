import { useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { lgpdText } from '../../../i18n/lgpd';
import { unreadableText } from '../../../i18n/unreadable';
import { Badge, Button, buttonClasses, FormField, Input, Textarea } from '../../ui';
import { Notice, SectionCard } from '../AdmUi';
import type { LgpdContact, LgpdRequestDetail, RestrictedCount } from './types';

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
        <Notice tone="warning" title="Verificação de identidade pendente" titleAs="h2">
            <p className="mt-1">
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
        </Notice>
    );
}

/** What the person approving the copy has to know before sending it: what is not in it. */
function LeftOut({ counts }: { counts: RestrictedCount[] }) {
    const some = counts.filter((entry) => entry.count > 0);
    return (
        <div className="mt-3 text-sm">
            <p className="font-medium text-foreground">
                {some.length > 0 ? lgpdText.leftOut.confidential : lgpdText.leftOut.noConfidential}
            </p>
            {some.length > 0 && (
                <ul className="mt-1 list-disc pl-5">
                    {some.map((entry) => (
                        <li key={entry.kind}>
                            {entry.label}: {entry.count}
                        </li>
                    ))}
                </ul>
            )}
            <p className="mt-1 text-foreground-muted">{lgpdText.leftOut.sealed}</p>
        </div>
    );
}

export function ExportSection({ request, leftOut }: Request & { leftOut: RestrictedCount[] | null }) {
    const form = useForm({ expected_revision: request.revision });
    const submit = submitTo(form, request, 'exportar');
    const ready = request.export_status === 'ready';
    return (
        <SectionCard
            title="Pacote de exportação (JSON + resumo)"
            description="Armazenado criptografado no Cofre com validade de 7 dias. Processos em segredo de justiça, credenciais e notas privilegiadas ficam de fora, assim como os registros confidenciais contados abaixo. Pedidos de documentos de processos confidenciais e explicações deles publicadas no portal ainda entram na cópia: confira antes de enviar."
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
            {leftOut && <LeftOut counts={leftOut} />}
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

/** The answer as the person typed it, or the saved or ready text that fits the current choice. */
export function useAnswer(request: LgpdRequestDetail, decision?: string) {
    const [typed, setTyped] = useState<string | null>(null);
    const ready = (!request.response_saved && decision && request.response_templates?.[decision]) || null;
    return { typed, setTyped, value: typed ?? ready ?? request.response_text };
}

type Answer = ReturnType<typeof useAnswer>;

function AnswerField({ request, answer }: Request & { answer: Answer }) {
    return (
        <>
            {request.response_unreadable && <Notice tone="warning">{unreadableText.replaceHint}</Notice>}
            <Textarea
                aria-label="Resposta ao titular"
                rows={4}
                value={answer.value}
                onChange={(e) => answer.setTyped(e.target.value)}
                required
            />
        </>
    );
}

/**
 * The answer of a deletion request nobody decided yet. It cannot go out: it would say what was not done. Who decides
 * may already write it, because a typed text is saved together with the decision.
 */
export function AnswerAfterDecision({ request, answer }: Request & { answer: Answer }) {
    const canDecide = request.can_decide_deletion;
    return (
        <SectionCard title="Resposta ao titular">
            <div className="space-y-3">
                <Notice tone="warning" title={lgpdText.decisionMissing.title}>
                    {canDecide ? lgpdText.decisionMissing.decide : lgpdText.decisionMissing.other}
                </Notice>
                {canDecide && <AnswerField request={request} answer={answer} />}
            </div>
        </SectionCard>
    );
}

function sentAt(seconds: number) {
    return new Date(seconds * 1000).toLocaleString('pt-BR', { timeZone: 'America/Sao_Paulo' });
}

function LastInterim({ request }: Request) {
    if (!request.interim_text || !request.interim_sent_at) return null;
    return (
        <div className="rounded-control bg-surface-subtle p-3 text-sm">
            <p className="font-medium text-foreground">
                {lgpdText.interim.sent} {sentAt(request.interim_sent_at)}
            </p>
            <p className="mt-1 whitespace-pre-line text-foreground-muted">{request.interim_text}</p>
        </div>
    );
}

/** An answer that goes out before the decision. The request stays open, and the page says so. */
export function InterimSection({ request }: Request) {
    const form = useForm({ expected_revision: request.revision, interim_text: request.interim_template });
    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.transform((data) => ({ ...data, expected_revision: request.revision }));
        form.post(`/adm/lgpd/${request.id}/resposta-provisoria`, { preserveScroll: true });
    };
    const portal = request.channel === 'client_portal';
    return (
        <SectionCard
            title={lgpdText.interim.title}
            description={portal ? lgpdText.interim.portal : lgpdText.interim.manual}
        >
            <form onSubmit={submit} className="space-y-3">
                <LastInterim request={request} />
                <FormField id="lgpd-interim" label={lgpdText.interim.label} required error={form.errors.interim_text}>
                    <Textarea
                        rows={4}
                        value={form.data.interim_text}
                        onChange={(e) => form.setData('interim_text', e.target.value)}
                    />
                </FormField>
                <Button type="submit" variant="secondary" loading={form.processing}>
                    {lgpdText.interim.send}
                </Button>
            </form>
        </SectionCard>
    );
}

export function ResponseSection({ request, answer }: Request & { answer: Answer }) {
    const form = useForm({ expected_revision: request.revision, response_text: '' });
    const submit = (e: FormEvent) => {
        e.preventDefault();
        // Taken now, not when the section first appeared: another action on this page moves the revision.
        form.transform(() => ({ expected_revision: request.revision, response_text: answer.value }));
        form.post(`/adm/lgpd/${request.id}/resposta`, { preserveScroll: true });
    };
    const hint =
        request.channel === 'client_portal'
            ? 'Será exibida diretamente na caixa do Portal do Cliente.'
            : 'Registre a resposta final para envio manual ao titular.';
    return (
        <SectionCard title="Resposta ao titular" description={hint}>
            <form onSubmit={submit} className="space-y-3">
                {request.awaits_answer && (
                    <Notice tone="warning" title={lgpdText.answerMissing.title}>
                        {lgpdText.answerMissing.text}
                    </Notice>
                )}
                <AnswerField request={request} answer={answer} />
                {form.errors.response_text && <Notice tone="danger">{form.errors.response_text}</Notice>}
                <Button type="submit" loading={form.processing}>
                    Registrar e enviar resposta
                </Button>
            </form>
        </SectionCard>
    );
}
