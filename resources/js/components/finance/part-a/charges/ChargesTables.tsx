import { router } from '@inertiajs/react';
import { useState } from 'react';

import { paymentChargeText as t } from '../../../../i18n/finance';
import { formatFinanceCents } from '../../../../i18n/finance-money';
import { unreadableText } from '../../../../i18n/unreadable';
import { useSingleFlight } from '../../../../lib/useSingleFlight';
import { Button, Card, TableBody, TableCell, TableEmpty, TableRow } from '../../../ui';
import { FinanceTable, HeadRow, rowHeaderClass, SectionTitle } from '../shared';
import { CANCELLABLE_STATUSES, type Charge, datePtBr, type InboxError } from './types';

function CopyValue({ label, value }: { label: string; value: string }) {
    const [copied, setCopied] = useState(false);
    async function copy() {
        if (!navigator.clipboard) return;
        await navigator.clipboard.writeText(value);
        setCopied(true);
    }
    return (
        <div className="grid gap-2">
            <code className="break-all font-mono text-xs">{value}</code>
            <Button variant="secondary" size="sm" onClick={copy}>
                {copied ? t.copied : label}
            </Button>
            <span aria-live="polite" className="sr-only">
                {copied ? t.copied : ''}
            </span>
        </div>
    );
}

function PaymentCell({ charge }: { charge: Charge }) {
    return (
        <TableCell className="max-w-xs">
            {charge.payment_unreadable && <p>{unreadableText.payment}</p>}
            {charge.payment_payload && charge.kind === 'pix' && (
                <CopyValue label={t.copyPix} value={charge.payment_payload} />
            )}
            {charge.payment_payload && charge.kind === 'boleto' && (
                <a
                    className="ax-focus-ring rounded-control underline underline-offset-4"
                    href={charge.payment_payload}
                    target="_blank"
                    rel="noreferrer"
                >
                    {t.openBoleto}
                </a>
            )}
            {charge.payment_line && charge.kind === 'boleto' && (
                <CopyValue label={t.copyBoletoLine} value={charge.payment_line} />
            )}
        </TableCell>
    );
}

function CancelCharge({ chargeId }: { chargeId: number }) {
    const { run, sending } = useSingleFlight();
    const cancel = () =>
        void run((done) => router.post(`/erp/financeiro/cobrancas/${chargeId}/cancelamento`, {}, { onFinish: done }));
    return (
        <Button variant="secondary" size="sm" disabled={sending} onClick={cancel}>
            {t.cancel}
        </Button>
    );
}

function ChargeRow({ charge, canManage }: { charge: Charge; canManage: boolean }) {
    return (
        <TableRow>
            <th scope="row" className={rowHeaderClass}>
                {charge.kind.toUpperCase()} #{charge.id}
            </th>
            <TableCell>
                {t.titleNumber} {charge.title_id}
            </TableCell>
            <TableCell className="tabular-nums">
                <p>{formatFinanceCents(charge.amount_cents)}</p>
                {charge.contributions_not_calculated && (
                    <p className="mt-0.5 text-xs text-warning-emphasis">Retenção de PIS/COFINS/CSLL não calculada</p>
                )}
            </TableCell>
            <TableCell className="tabular-nums">{datePtBr(charge.due_on)}</TableCell>
            <TableCell>{t.statusLabels[charge.status] ?? charge.status}</TableCell>
            <PaymentCell charge={charge} />
            <TableCell>
                {canManage && CANCELLABLE_STATUSES.includes(charge.status) && <CancelCharge chargeId={charge.id} />}
            </TableCell>
        </TableRow>
    );
}

/** Issued charges (PIX/boleto) with copy and cancel actions. */
export function ChargesListSection({ charges, canManage }: { charges: Charge[]; canManage: boolean }) {
    return (
        <Card as="section" aria-labelledby="charges-list-heading" className="grid gap-3 p-4 sm:p-5">
            <SectionTitle id="charges-list-heading" size="lg">
                {t.issuedCharges}
            </SectionTitle>
            <FinanceTable label={t.chargesCaption} caption={t.chargesCaption} minWidth="min-w-[760px]">
                <HeadRow labels={[t.charge, t.title, t.value, t.dueDate, t.status, t.payment, t.actions]} />
                <TableBody>
                    {charges.map((charge) => (
                        <ChargeRow key={charge.id} charge={charge} canManage={canManage} />
                    ))}
                    {charges.length === 0 && <TableEmpty colSpan={7}>{t.noCharges}</TableEmpty>}
                </TableBody>
            </FinanceTable>
        </Card>
    );
}

/** Provider webhook/charge processing errors (administrators only). */
export function InboxErrorsSection({ items }: { items: InboxError[] }) {
    return (
        <Card as="section" aria-labelledby="inbox-errors-heading" className="grid gap-3 p-4 sm:p-5">
            <SectionTitle id="inbox-errors-heading" size="lg">
                {t.webhookErrors}
            </SectionTitle>
            <FinanceTable label={t.webhookErrorsCaption} caption={t.webhookErrorsCaption} minWidth="min-w-[520px]">
                <HeadRow labels={[t.event, t.code, t.attempts, t.received]} />
                <TableBody>
                    {items.map((item) => (
                        <TableRow key={item.id}>
                            <th scope="row" className={rowHeaderClass}>
                                {item.kind === 'webhook' ? t.event : t.charge} #{item.id}
                            </th>
                            <TableCell>{item.error_code ?? 'erro'}</TableCell>
                            <TableCell className="tabular-nums">{item.attempts}/8</TableCell>
                            <TableCell className="tabular-nums">{datePtBr(item.received_at)}</TableCell>
                        </TableRow>
                    ))}
                    {items.length === 0 && <TableEmpty colSpan={4}>{t.noWebhookErrors}</TableEmpty>}
                </TableBody>
            </FinanceTable>
        </Card>
    );
}
