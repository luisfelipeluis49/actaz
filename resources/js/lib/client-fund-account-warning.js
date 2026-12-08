/** The transit account is preferred; bank and cash accounts require an explicit confirmation. */
export function requiresClientFundAccountConfirmation(kind) {
    return kind === 'banco' || kind === 'caixa';
}
