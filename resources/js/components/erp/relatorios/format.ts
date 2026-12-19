import { lossReasons } from '../../../i18n/crm';
import { reportsText } from '../../../i18n/relatorios';

export type Format = 'text' | 'int' | 'brl' | 'pct_bp' | 'days';

export interface Metric {
    label: string;
    format: Format;
    value: number | null;
}

export interface Column {
    label: string;
    format: Format;
}

export interface Report {
    metrics: Metric[];
    columns: Column[];
    rows: (string | number | null)[][];
}

const brl = new Intl.NumberFormat('pt-BR', {
    style: 'currency',
    currency: 'BRL',
});
const integer = new Intl.NumberFormat('pt-BR');
const percent = new Intl.NumberFormat('pt-BR', {
    style: 'percent',
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
});

/** Formats a cell by the server's format key. Money arrives in cents and conversion in basis points. */
export function formatValue(value: string | number | null, format: Format): string {
    if (value === null || value === undefined) {
        return reportsText.empty;
    }
    if (typeof value === 'string') {
        return value;
    }
    switch (format) {
        case 'brl':
            return brl.format(value / 100);
        case 'pct_bp':
            return percent.format(value / 10000);
        case 'days':
            return `${integer.format(value)} ${reportsText.days}`;
        default:
            return integer.format(value);
    }
}

/** Loss-reason keys show their pt-BR label; other cells show as the server sent them. */
export function cellText(value: string | number | null, column: Column, rowLabelColumn: boolean): string {
    const labels = lossReasons as Record<string, string>;
    if (rowLabelColumn && typeof value === 'string' && labels[value]) {
        return labels[value];
    }
    return formatValue(value, column.format);
}

/** pt-BR label of a report tab, falling back to its key. */
export function tabLabel(tab: string): string {
    return reportsText.tabs[tab as keyof typeof reportsText.tabs] ?? tab;
}
