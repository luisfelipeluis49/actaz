/** "Segredo de justiça" marker (Art. 189 CPC, #28). Shown only to users who may see the case. */
export default function SealedBadge() {
    return (
        <span className="inline-flex items-center rounded-full border border-amber-300 bg-amber-50 px-2 py-0.5 text-xs font-medium text-amber-900">
            Segredo de justiça
        </span>
    );
}
