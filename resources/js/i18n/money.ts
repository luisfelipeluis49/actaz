export function formatMoneyCents(value: string): string {
    const cents = BigInt(value);
    const sign = cents < 0n ? '-' : '';
    const absolute = cents < 0n ? -cents : cents;
    const whole = (absolute / 100n).toString().replace(/\B(?=(\d{3})+(?!\d))/g, '.');
    return `${sign}R$ ${whole},${(absolute % 100n).toString().padStart(2, '0')}`;
}
