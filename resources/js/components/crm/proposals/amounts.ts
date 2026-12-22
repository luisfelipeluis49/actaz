export type Unit = 'R$' | '%';

/** The server's limits, in cents and in hundredths of a percent. */
export const LIMITS: Record<Unit, number> = { R$: 1_000_000_000_000, '%': 10_000 };

const FORMATS: Record<Unit, Intl.NumberFormat> = {
    R$: new Intl.NumberFormat('pt-BR', { minimumFractionDigits: 2, maximumFractionDigits: 2 }),
    '%': new Intl.NumberFormat('pt-BR', { maximumFractionDigits: 2 }),
};

/** As a person would write it: 150000 → "1.500,00", 1250 → "12,5". */
export const formatAmount = (hundredths: number | null, unit: Unit) =>
    hundredths === null ? '' : FORMATS[unit].format(hundredths / 100);

const THOUSANDS_DOT = /\.(?=\d{3}(?!\d))/g;

/**
 * "1.500,00", "1500,5" and "1500" as whole hundredths, so the server never gets a fraction; `null`
 * when it is not an amount or passes the limit.
 */
export function parseAmount(typed: string, unit: Unit): number | null {
    const match = /^(\d{1,11})(?:[,.](\d{0,2}))?$/.exec(typed.trim().replace(THOUSANDS_DOT, ''));
    if (!match) return null;
    const amount = Number(match[1]) * 100 + Number((match[2] ?? '').padEnd(2, '0'));
    return amount <= LIMITS[unit] ? amount : null;
}
