/**
 * Formatting for the conversion reports (#38). Plain JS so `node --test` can check it without a bundler.
 */

/**
 * Basis points to a pt-BR percentage with one decimal, computed from integers ("33,3%").
 * Returns `emptyLabel` when there is no outcome yet (null).
 */
export function formatConversion(bp, emptyLabel) {
    if (bp === null || bp === undefined) {
        return emptyLabel;
    }
    const tenths = Math.floor((bp + 5) / 10);
    return `${Math.floor(tenths / 10)},${tenths % 10}%`;
}

/** `2027-01` to `01/2027`, without going through Date (which can shift the month by time zone). */
export function formatMonth(month) {
    const [year, number] = month.split('-');
    return `${number}/${year}`;
}
