import { nfseTaxText as tax } from '../../../i18n/nfse-tax';
import { FormField, Input, Select } from '../../ui';
import type { NfsePurchase } from './useNfsePreview';

const t = tax.purchase;
/** Payment and service in different notes: the second one names the first. */
const needsReference = (kind: string) => kind === '2' || kind === '3';

type Props = { purchase: NfsePurchase; onChange: (purchase: NfsePurchase) => void };

export function PurchaseFields({ purchase, onChange }: Props) {
    return (
        <section aria-label={t.title} className="grid gap-2 rounded-control border border-border p-3">
            <p className="text-sm font-semibold text-foreground">{t.title}</p>
            <FormField label={t.kind} hint={t.kindHint}>
                <Select value={purchase.kind} onChange={(e) => onChange({ ...purchase, kind: e.target.value })}>
                    {t.kinds.map(({ value, label }) => (
                        <option key={value} value={value}>
                            {label}
                        </option>
                    ))}
                </Select>
            </FormField>
            {needsReference(purchase.kind) && (
                <FormField label={t.reference} hint={t.referenceHint}>
                    <Input
                        maxLength={60}
                        value={purchase.reference}
                        onChange={(e) => onChange({ ...purchase, reference: e.target.value })}
                    />
                </FormField>
            )}
        </section>
    );
}
