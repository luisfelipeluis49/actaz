import { financeText as text } from '../../../i18n/finance';
import { CheckField } from './CheckField';
import type { LedgerCategory } from './ledger-types';

type IncomeRefundProps = {
    category?: LedgerCategory;
    direction: string;
    checked: boolean;
    error?: string;
    onChange: (checked: boolean) => void;
};

/** Money out on an income category lowers the revenue and the taxes: the person says that it is given back. */
export function IncomeRefund({ category, direction, ...field }: IncomeRefundProps) {
    if (category?.nature !== 'receita' || direction !== 'saida') return null;
    return <CheckField label={text.incomeRefund} hint={text.incomeRefundHint} {...field} />;
}
