/** What a bank account number can hold: digits, a hyphen and the check digit X (#519). The server checks the order. */
export const accountNumberInput = (typed: string) => typed.toUpperCase().replace(/[^\dX-]/g, '');
