/** The unified court number: seven digits, a check pair, the year and the court. */
const COURT_NUMBER = /^\d{7}-\d{2}\./;

/** A case as the server names it: its court number, in the font of codes, or its title. */
export function CaseReference({ text }: { text: string | null }) {
    if (!text) return null;
    return COURT_NUMBER.test(text) ? <span className="font-mono">{text}</span> : text;
}
