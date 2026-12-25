import { formatFinanceCents } from '../../../i18n/finance-money';

/** "R$ 1.234,56"; below zero with the same sign as money that left, "− R$ 1.234,56". */
export const money = (cents: string) => formatFinanceCents(cents).replace('-', '−\u00a0');

/** i64 cents (string) → `1234,56` for a BRL text input, exact via BigInt. */
export const centsInput = (value: string) => {
    const cents = BigInt(value);
    const sign = cents < 0n ? '-' : '';
    const absolute = cents < 0n ? -cents : cents;
    return `${sign}${absolute / 100n},${(absolute % 100n).toString().padStart(2, '0')}`;
};

/** i64 cents (string) → `1.234,56` for a BRL text input: the dots make an amount that is too high stand out. */
export const groupedCentsInput = (value: string) => formatFinanceCents(value).replace(/R\$\s/, '');

/**
 * `1.234,56` → `"123456"` cents, or null when the text is not a BRL amount. As on the server, a dot only groups
 * thousands: `500.00` is refused, not read as R$ 50.000,00, and so is a comma without cents.
 */
export const parseBrlCents = (value: string): string | null => {
    const clean = value.trim();
    if (!/^(\d+|\d{1,3}(\.\d{3})+)(,\d{1,2})?$/.test(clean)) return null;
    const [reais, centavos = ''] = clean.replaceAll('.', '').split(',');
    return (BigInt(reais) * 100n + BigInt(centavos.padEnd(2, '0') || '0')).toString();
};

/** The answer to text that is no amount, with the same words as the server. */
export const UNCLEAR_AMOUNT = 'Informe um valor em reais, como 1.500,00.';

/** Cents of an amount that may stay empty: nothing typed is zero, unreadable text is null and must not be sent. */
export const optionalCents = (value: string) => (value.trim() === '' ? '0' : parseBrlCents(value));

export const sumCents = (values: string[]) => values.reduce((total, cents) => total + BigInt(cents), 0n).toString();
export const isZero = (cents: string) => BigInt(cents) === 0n;
