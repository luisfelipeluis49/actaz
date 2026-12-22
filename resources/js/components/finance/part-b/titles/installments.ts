import { nextMonthlyDue, shortDate } from '../dates';
import { money, parseBrlCents } from '../money';

const MAX = 60;

/** Value of each instalment as the server divides it: the cents left over go to the first one. */
function split(total: string, count: number) {
    const each = BigInt(total) / BigInt(count);
    return { each, first: each + (BigInt(total) % BigInt(count)) };
}

function span(firstDue: string, count: number): string {
    let last = firstDue;
    for (let i = 1; i < count; i += 1) last = nextMonthlyDue(last);
    return `, de ${shortDate(firstDue, last)} a ${shortDate(last)}`;
}

/**
 * Says what a title in instalments will become: "6 parcelas de R$ 1.200,00, de 10/01 a 10/06/2027".
 * `null` while there is nothing to say: one instalment, or a value that is not there yet.
 */
export function installmentText(amountBrl: string, installments: string, firstDue: string): string | null {
    const total = parseBrlCents(amountBrl);
    const count = Number(installments);
    if (!total || !Number.isInteger(count) || count < 2 || count > MAX) return null;
    const { each, first } = split(total, count);
    if (each === 0n) return null;
    const others = count === 2 ? 'a outra' : 'as outras';
    const values =
        first === each
            ? `${count} parcelas de ${money(each.toString())}`
            : `${count} parcelas, a primeira de ${money(first.toString())} e ${others} de ${money(each.toString())}`;
    return values + (firstDue ? span(firstDue, count) : '');
}
