/** Formats exact integer cents without converting a monetary value to Number. */
export function formatFinanceCents(cents) {
    const value = BigInt(cents);
    const negative = value < 0n;
    const absolute = negative ? -value : value;
    const reais = new Intl.NumberFormat('pt-BR').format(absolute / 100n);
    const centavos = (absolute % 100n).toString().padStart(2, '0');
    return `${negative ? '-' : ''}R$\u00a0${reais},${centavos}`;
}
