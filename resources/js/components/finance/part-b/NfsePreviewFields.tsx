import { invoicingText as text } from '../../../i18n/invoicing';
import { nfseTaxText } from '../../../i18n/nfse-tax';
import { cn, Facts } from '../../ui';
import { money, type NfseFeeSplit, type NfsePreview } from './invoicing-types';

const t = text.nfse;

function AmountRow({ label, cents, total }: { label: string; cents: string | null; total?: boolean }) {
    return (
        <div className={cn('flex justify-between gap-4', total && 'border-t border-border pt-1 font-semibold')}>
            <dt>{label}</dt>
            <dd className="whitespace-nowrap tabular-nums">
                {cents === null ? text.withholdingPreview.notCalculated : money(cents)}
            </dd>
        </div>
    );
}

export function PreviewAmounts({ preview }: { preview: NfsePreview }) {
    const typed = preview.typed_withheld_cents ?? null;
    return (
        <section aria-label={t.valuesTitle} data-nfse="amounts">
            <dl className="grid gap-1 text-sm">
                <AmountRow label={t.amounts.gross} cents={preview.service_gross_cents} />
                <AmountRow label={t.amounts.expenses} cents={preview.expense_excluded_cents} />
                <AmountRow label={t.amounts.iss} cents={preview.iss_cents} />
                {preview.irrf_calculated !== false && <AmountRow label={t.amounts.irrf} cents={preview.irrf_cents} />}
                {typed === null ? (
                    <AmountRow
                        label={t.amounts.csll}
                        cents={preview.contributions_calculated ? preview.csll_cents : null}
                    />
                ) : (
                    <AmountRow label={t.amounts.typed} cents={typed} />
                )}
                {preview.csrf_cents !== '0' && <AmountRow label={t.amounts.csrf} cents={preview.csrf_cents} />}
                <AmountRow label={t.amounts.net} cents={preview.net_cents} total />
            </dl>
        </section>
    );
}

/** Always in sight, because the owner of the fee must see what the taxes take from it. */
export function PreviewFeeSplit({ split, invoiceNet }: { split: NfseFeeSplit; invoiceNet: string }) {
    const { service, cbs, ibs, total, included, estimate, estimateTitle, estimateShortfall, shortfall } =
        nfseTaxText.split;
    const estimated = split.divided_by_authority;
    const title = estimated ? estimateTitle : nfseTaxText.split.title;
    const missing = money(split.shortfall_cents);
    return (
        <section aria-label={title} data-nfse="split" className="grid gap-2 border-t border-border pt-4 text-sm">
            <h3 className="font-semibold text-foreground">{title}</h3>
            <dl className="grid gap-1">
                <AmountRow label={service} cents={split.service_cents} />
                <AmountRow label={cbs} cents={split.cbs_cents} />
                <AmountRow label={ibs} cents={split.ibs_cents} />
                <AmountRow label={total} cents={split.total_cents} total />
            </dl>
            <p className="text-foreground-muted">{included}</p>
            {estimated && <p>{estimate}</p>}
            {split.shortfall_cents !== '0' && (
                <p>{estimated ? estimateShortfall(missing) : shortfall(missing, money(invoiceNet))}</p>
            )}
        </section>
    );
}

const competence = (value: string) => value.split('-').reverse().join('/');

export function PreviewFacts({ preview }: { preview: NfsePreview }) {
    const { fields } = t;
    const environment = preview.environment === 'homologacao' ? t.testEnvironment : t.productionEnvironment;
    const taker = `${preview.taker_name} (${preview.taker_document_masked ?? t.noDocument})`;
    return (
        <section aria-label={t.dataTitle}>
            <Facts
                missing={false}
                items={[
                    { label: fields.taker, value: taker, wide: true },
                    { label: fields.description, value: preview.service_description, wide: true },
                    { label: fields.issuerCnpj, value: preview.issuer_cnpj ?? '—' },
                    { label: fields.issuerIm, value: preview.issuer_im },
                    { label: fields.invoice, value: preview.invoice_number },
                    { label: fields.competence, value: competence(preview.competence_month) },
                    { label: fields.environment, value: environment },
                    { label: fields.provider, value: preview.provider_label ?? t.unresolvedProvider },
                    { label: fields.municipality, value: preview.municipality_ibge ?? '—' },
                    { label: fields.regime, value: preview.tax_regime_label },
                    { label: fields.serviceCode, value: preview.national_service_code },
                    { label: fields.municipalServiceCode, value: preview.municipal_service_code },
                    { label: fields.nbs, value: preview.nbs_code },
                    ...preview.provider_lines.map((line) => ({ ...line, wide: true })),
                ]}
            />
        </section>
    );
}
