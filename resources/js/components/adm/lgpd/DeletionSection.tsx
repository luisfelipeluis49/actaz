import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { formatDateBr, lgpdText } from '../../../i18n/lgpd';
import { unreadableText } from '../../../i18n/unreadable';
import {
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
import { Notice, SectionCard } from '../AdmUi';
import type { DeletionPreview, LgpdRequestDetail } from './types';

const DECISIONS = [
    { value: 'atendida', label: 'Executar eliminação / anonimização' },
    { value: 'negada_parcial', label: 'Anonimização parcial com retenção' },
    { value: 'negada', label: 'Recusar integralmente' },
];

function DeletionMatrix({ preview }: { preview: DeletionPreview }) {
    return (
        <Table caption="Matriz de decisão de eliminação" captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>Categoria</TableHeaderCell>
                    <TableHeaderCell>Ação</TableHeaderCell>
                    <TableHeaderCell>Base legal / Prazo</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {preview.categories.map((cat) => (
                    <TableRow key={cat.category}>
                        <TableCell className="font-medium">
                            {cat.label} ({cat.count})
                        </TableCell>
                        <TableCell>{cat.action_label}</TableCell>
                        <TableCell className="text-foreground-muted">
                            {cat.legal_basis ?? 'Sem retenção legal obrigatória'}
                            {cat.retained_until ? ` — até ${formatDateBr(cat.retained_until)}` : ''}
                        </TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

/** The decision being prepared, and the answer text the person typed (`null` while they typed none). */
type Choice = { decision: string; onDecision: (decision: string) => void; typedAnswer: string | null };

/** Asked from the person who registered the request, when nobody else in the firm may decide it. */
function AloneReason(props: { value: string; onChange: (value: string) => void; error?: string }) {
    return (
        <Notice tone="warning" title={lgpdText.alone.title}>
            <p>{lgpdText.alone.text}</p>
            <div className="mt-3">
                <FormField id="del-alone" label={lgpdText.alone.label} required error={props.error}>
                    <Input value={props.value} onChange={(e) => props.onChange(e.target.value)} />
                </FormField>
            </div>
        </Notice>
    );
}

function DecisionFields(props: {
    choice: Choice;
    reason: string;
    onReason: (value: string) => void;
    reasonHint?: string;
}) {
    const { choice, reason, onReason } = props;
    return (
        <div className="grid gap-3 sm:grid-cols-2">
            <FormField id="del-status" label="Decisão">
                <Select
                    value={choice.decision}
                    onChange={(e) => choice.onDecision(e.target.value)}
                    options={DECISIONS}
                />
            </FormField>
            <FormField id="del-reason" label="Motivo legal (obrigatório em retenção/recusa)" hint={props.reasonHint}>
                <Input
                    value={reason}
                    onChange={(e) => onReason(e.target.value)}
                    placeholder="Ex.: Processo em andamento (art. 7º, VI, e art. 16, I, LGPD)"
                />
            </FormField>
        </div>
    );
}

function DeletionForm({ request, choice }: { request: LgpdRequestDetail; choice: Choice }) {
    const form = useForm({ reason: request.decision_reason ?? '', alone_reason: '' });
    const submit = (e: FormEvent) => {
        e.preventDefault();
        // A ready text the person did not touch is not saved: the server writes the one that fits the outcome.
        form.transform((data) => ({
            expected_revision: request.revision,
            status: choice.decision,
            reason: data.reason,
            alone_reason: request.decides_alone ? data.alone_reason : null,
            response_text: choice.typedAnswer,
        }));
        form.post(`/adm/lgpd/${request.id}/decisao-eliminacao`, { preserveScroll: true });
    };
    return (
        <form onSubmit={submit} className="space-y-3 pt-2">
            <DecisionFields
                choice={choice}
                reason={form.data.reason}
                onReason={(value) => form.setData('reason', value)}
                reasonHint={request.decision_reason_unreadable ? unreadableText.fieldHint : undefined}
            />
            {request.decides_alone && (
                <AloneReason
                    value={form.data.alone_reason}
                    onChange={(value) => form.setData('alone_reason', value)}
                    error={form.errors.alone_reason}
                />
            )}
            <Button type="submit" variant="danger" loading={form.processing}>
                Executar decisão de eliminação
            </Button>
        </form>
    );
}

/** Erasure decision matrix (what is deleted, anonymised or retained by law) and, until the decision, its form. */
export function DeletionSection({
    request,
    preview,
    choice,
    decided,
}: {
    request: LgpdRequestDetail;
    preview: DeletionPreview | null;
    choice: Choice;
    decided: boolean;
}) {
    return (
        <SectionCard title="Matriz de decisão de eliminação">
            <div className="space-y-4">
                {preview && <DeletionMatrix preview={preview} />}
                {!decided && request.can_decide_deletion && <DeletionForm request={request} choice={choice} />}
                {!decided && !request.can_decide_deletion && (
                    <Notice tone="warning">
                        Segregação de funções: outro membro com permissão lgpd.gerir deve decidir esta eliminação.
                    </Notice>
                )}
            </div>
        </SectionCard>
    );
}
