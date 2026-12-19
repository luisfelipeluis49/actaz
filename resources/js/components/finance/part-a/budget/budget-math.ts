/** Budget grid helpers (moved verbatim from `pages/Erp/Finance/Budget.tsx`). Money stays in i64 cents strings. */
export type Category = { id: number; name: string; nature: string; active: boolean };
export type BudgetLine = {
    id: number;
    category_id: number;
    category_name: string;
    month: number;
    planned_cents: string;
    actual_cents: string;
    variance_cents: string;
    variance_bps: string | null;
};
export type SummaryRow = {
    period: string;
    category: string;
    planned: bigint;
    actual: bigint;
    variance: bigint;
    varianceBps: string | null;
};

export const months = [
    'Janeiro',
    'Fevereiro',
    'Março',
    'Abril',
    'Maio',
    'Junho',
    'Julho',
    'Agosto',
    'Setembro',
    'Outubro',
    'Novembro',
    'Dezembro',
];
export const eligible = (category: Category) =>
    category.active && !['transferencia', 'passivo_terceiros', 'despesa_pessoal'].includes(category.nature);
export const keyFor = (category: number, month: number) => `${category}:${month}`;
export const centsToInput = (value: string) => {
    const amount = BigInt(value);
    const absolute = amount < 0n ? -amount : amount;
    return `${amount < 0n ? '-' : ''}${absolute / 100n},${(absolute % 100n).toString().padStart(2, '0')}`;
};
export function inputToCents(value: string): string | null {
    const normalized = value.trim().replace(/\./g, '').replace(',', '.');
    if (!/^\d+(\.\d{1,2})?$/.test(normalized)) return null;
    const [reais, cents = ''] = normalized.split('.');
    try {
        return (BigInt(reais) * 100n + BigInt(cents.padEnd(2, '0') || '0')).toString();
    } catch {
        return null;
    }
}

export function initialValues(lines: BudgetLine[]): Record<string, string> {
    const initial: Record<string, string> = {};
    for (const line of lines) initial[keyFor(line.category_id, line.month)] = centsToInput(line.planned_cents);
    return initial;
}

export function summarized(lines: BudgetLine[], year: number, period: 'trimestre' | 'ano'): SummaryRow[] {
    const totals = new Map<string, { period: string; category: string; planned: bigint; actual: bigint }>();
    for (const line of lines) {
        const label = period === 'ano' ? String(year) : `T${Math.ceil(line.month / 3)}`;
        const key = `${label}:${line.category_name}`;
        const current = totals.get(key) ?? { period: label, category: line.category_name, planned: 0n, actual: 0n };
        current.planned += BigInt(line.planned_cents);
        current.actual += BigInt(line.actual_cents);
        totals.set(key, current);
    }
    return Array.from(totals.values()).map((row) => ({
        ...row,
        variance: row.actual - row.planned,
        varianceBps: row.planned === 0n ? null : (((row.actual - row.planned) * 10_000n) / row.planned).toString(),
    }));
}

export function serializeLines(rows: Category[], values: Record<string, string>, lines: BudgetLine[]) {
    return rows.flatMap((category) =>
        months.map((_, index) => {
            const month = index + 1;
            const planned = inputToCents(values[keyFor(category.id, month)] ?? '0');
            const existing = lines.find((line) => line.category_id === category.id && line.month === month);
            return {
                line_id: existing && existing.id > 0 ? existing.id : undefined,
                category_id: category.id,
                month,
                planned_cents: planned ?? '-1',
            };
        }),
    );
}
