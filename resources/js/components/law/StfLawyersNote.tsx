/** CNJ segment `J` of a case number (Res. CNJ 65/2008: NNNNNNN-DD.AAAA.J.TR.OOOO), formatted or as 20 digits. */
function cnjSegment(caseNumber: string | null): string | null {
    const digits = (caseNumber ?? '').replace(/\D/g, '');
    return digits.length === 20 ? digits.charAt(13) : null;
}

/**
 * STF cases (#104, H5): a publication naming any one of the constituted lawyers starts the deadline (RISTF art. 82,
 * § 2º), so the firm must watch the case number and every lawyer on record. Renders nothing for other courts.
 */
export default function StfLawyersNote({ caseNumber }: { caseNumber: string | null }) {
    if (cnjSegment(caseNumber) !== '1') {
        return null;
    }

    return (
        <aside
            aria-label="Intimações no STF"
            className="rounded-card border border-border bg-warning-subtle p-4 text-sm text-warning-emphasis"
        >
            Basta o nome de um dos advogados constituídos na publicação para o prazo correr (RISTF art. 82, § 2º);
            monitore pelo número do processo e por todos os patronos constituídos.
        </aside>
    );
}
