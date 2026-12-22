/** The server keeps rates as whole hundredths of a percent; people read and type percents. */

export const percentText = (hundredths: number) =>
    (hundredths / 100).toLocaleString('pt-BR', { maximumFractionDigits: 2, useGrouping: false });

/** "2,5" → 250; `null` when the text is not a percent between 0 and 100. */
export function hundredthsOf(percent: string): number | null {
    const match = /^(\d{1,3})(?:[,.](\d{1,2}))?$/.exec(percent.trim());
    if (!match) return null;
    const value = Number(match[1]) * 100 + Number((match[2] ?? '').padEnd(2, '0'));
    return value <= 10_000 ? value : null;
}
