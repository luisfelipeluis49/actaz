import { invoicingText as text } from '../../../i18n/invoicing';
import { cn, Facts } from '../../ui';
import { money, type NfsePreview } from './invoicing-types';

const t = text.nfse;

function AmountRow({ label, cents, total }: { label: string; cents: string; total?: boolean }) {
    return (
        <div className={cn('flex justify-between gap-4', total && 'border-t border-border pt-1 font-semibold')}>
            <dt>{label}</dt>
            <dd className="whitespace-nowrap tabular-nums">{money(cents)}</dd>
        </div>
    );
}

export function PreviewAmounts({ preview }: { preview: NfsePreview }) {
    return (
        <section aria-label={t.valuesTitle} data-nfse="amounts">
            <dl className="grid gap-1 text-sm">
                <AmountRow label={t.amounts.gross} cents={preview.service_gross_cents} />
                <AmountRow label={t.amounts.expenses} cents={preview.expense_excluded_cents} />
                <AmountRow label={t.amounts.iss} cents={preview.iss_cents} />
                <AmountRow label={t.amounts.irrf} cents={preview.irrf_cents} />
                <AmountRow label={t.amounts.csrf} cents={preview.csrf_cents} />
                <AmountRow label={t.amounts.net} cents={preview.net_cents} total />
            </dl>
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
