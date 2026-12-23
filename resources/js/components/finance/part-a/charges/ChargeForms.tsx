import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { paymentChargeText as t } from '../../../../i18n/finance';
import { formatFinanceCents } from '../../../../i18n/finance-money';
import { Button, Card, FormField, Input, Select } from '../../../ui';
import { FieldError, MutedText, SectionTitle } from '../shared';
import { type Charge, type ChargeableTitle, type Connection, datePtBr, OPEN_CHARGE_STATUSES } from './types';

type ChargeData = { kind: string; amount_brl: string; due_on: string };

function ChargeFields({ form }: { form: InertiaFormProps<ChargeData> }) {
    return (
        <>
            <FormField label={t.type} error={form.errors.kind}>
                <Select value={form.data.kind} onChange={(event) => form.setData('kind', event.target.value)}>
                    <option value="pix">PIX</option>
                    <option value="boleto">Boleto</option>
                </Select>
            </FormField>
            <FormField label={t.amount} error={form.errors.amount_brl}>
                <Input
                    inputMode="decimal"
                    value={form.data.amount_brl}
                    onChange={(event) => form.setData('amount_brl', event.target.value)}
                />
            </FormField>
            <FormField label={t.dueDate}>
                <Input
                    type="date"
                    value={form.data.due_on}
                    onChange={(event) => form.setData('due_on', event.target.value)}
                    required
                />
            </FormField>
        </>
    );
}

function ChargeForm({ title, connection }: { title: ChargeableTitle; connection: Connection | null }) {
    const form = useForm<ChargeData>({ kind: 'pix', amount_brl: '', due_on: title.due_on });
    const errors = form.errors as unknown as Record<string, string | undefined>;
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/erp/financeiro/titulos/${title.id}/cobrancas`);
    }
    return (
        <form onSubmit={submit} className="grid items-end gap-3 sm:grid-cols-3">
            <ChargeFields form={form} />
            <FieldError message={errors.document} className="sm:col-span-3" />
            <Button
                type="submit"
                variant="secondary"
                disabled={form.processing || !connection || connection.status !== 'active'}
            >
                {t.generate}
            </Button>
        </form>
    );
}

function TitleSummary({ title }: { title: ChargeableTitle }) {
    return (
        <div>
            <h3 className="font-medium text-foreground">
                {t.titleNumber} {title.id}
            </h3>
            <p className="text-sm">
                {title.contact_name ?? t.unnamedContact} · {t.balance}{' '}
                <span className="tabular-nums">{formatFinanceCents(title.outstanding_cents)}</span>
            </p>
            <p className="text-sm">
                {t.currentDueDate} {datePtBr(title.due_on)}
            </p>
            {title.contributions_not_calculated && (
                <p className="mt-1 text-xs text-warning-emphasis">
                    Retenção de PIS/COFINS/CSLL não calculada na fatura — confira o valor líquido antes de gerar a
                    cobrança.
                </p>
            )}
        </div>
    );
}

function TitleCard({
    title,
    connection,
    charges,
}: {
    title: ChargeableTitle;
    connection: Connection | null;
    charges: Charge[];
}) {
    const currentCharge = charges.find(
        (charge) => charge.title_id === title.id && OPEN_CHARGE_STATUSES.includes(charge.status),
    );
    return (
        <article className="grid gap-3 rounded-card border border-border bg-surface-subtle p-3 sm:grid-cols-[1fr_2fr]">
            <TitleSummary title={title} />
            {currentCharge ? (
                <p className="text-sm">
                    {t.activeChargeExists} ({currentCharge.kind.toUpperCase()},{' '}
                    {t.statusLabels[currentCharge.status] ?? currentCharge.status}).
                </p>
            ) : (
                <ChargeForm title={title} connection={connection} />
            )}
        </article>
    );
}

type CreateProps = {
    titles: ChargeableTitle[];
    orderedTitles: ChargeableTitle[];
    connection: Connection | null;
    charges: Charge[];
};

/** One card per open receivable: generate a PIX/boleto charge or see the live one. */
export function ChargeCreateSection({ titles, orderedTitles, connection, charges }: CreateProps) {
    return (
        <Card as="section" aria-labelledby="charge-create-heading" className="grid gap-4 p-4 sm:p-5">
            <div>
                <SectionTitle id="charge-create-heading" size="lg">
                    {t.createCharge}
                </SectionTitle>
                <MutedText>{t.genericDescriptionNotice}</MutedText>
            </div>
            {titles.length === 0 ? (
                <p>{t.noReceivables}</p>
            ) : (
                <div className="grid gap-4">
                    {orderedTitles.map((title) => (
                        <TitleCard key={title.id} title={title} connection={connection} charges={charges} />
                    ))}
                </div>
            )}
        </Card>
    );
}

function PayerDocumentForm({ contactId, name }: { contactId: number; name: string }) {
    const form = useForm({ document_kind: 'cpf', document: '' });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post(`/erp/financeiro/cobrancas/documentos/${contactId}`, { onSuccess: () => form.reset('document') });
    }
    return (
        <form
            onSubmit={submit}
            className="grid items-end gap-3 rounded-card border border-border p-3 sm:grid-cols-[1fr_1fr_2fr_auto]"
        >
            <p className="self-center font-medium text-foreground">{name}</p>
            <FormField label={t.documentType}>
                <Select
                    value={form.data.document_kind}
                    onChange={(event) => form.setData('document_kind', event.target.value)}
                >
                    <option value="cpf">CPF</option>
                    <option value="cnpj">CNPJ</option>
                </Select>
            </FormField>
            <FormField label={t.encryptedDocument} error={form.errors.document}>
                <Input
                    inputMode={form.data.document_kind === 'cnpj' ? 'text' : 'numeric'}
                    autoCapitalize="characters"
                    autoComplete="off"
                    value={form.data.document}
                    onChange={(event) => form.setData('document', event.target.value)}
                    required
                />
            </FormField>
            <Button type="submit" variant="secondary" disabled={form.processing}>
                {t.saveDocument}
            </Button>
        </form>
    );
}

/** Encrypted CPF/CNPJ of each payer, required by the provider before a boleto. */
export function PayerDocumentsSection({ contacts }: { contacts: Map<number, string> }) {
    return (
        <Card as="section" aria-labelledby="payer-documents-heading" className="grid gap-3 p-4 sm:p-5">
            <SectionTitle id="payer-documents-heading" size="lg">
                {t.payerDocuments}
            </SectionTitle>
            {[...contacts.entries()].map(([contactId, name]) => (
                <PayerDocumentForm key={contactId} contactId={contactId} name={name} />
            ))}
        </Card>
    );
}
