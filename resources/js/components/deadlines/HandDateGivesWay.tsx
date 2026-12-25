/** A date of a decision never gives way to a count without a word (#519). `saving` is what replaces it. */
export function HandDateGivesWay({ saving, className }: { saving: string; className?: string }) {
    return (
        <p className={className}>
            Essa data foi informada manualmente. Ao salvar {saving}, ela é substituída pela data calculada.
        </p>
    );
}
