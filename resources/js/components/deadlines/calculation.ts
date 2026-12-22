/** What the server's deadline engine says about one deadline (src/support/deadlines). Nothing is counted here. */
export interface TrailStep {
    date: string;
    kind: string;
    description: string;
    legal_basis: string | null;
}

export interface CalculationWarning {
    code: string;
    message: string;
}

export interface Calculation {
    fatal_date: string;
    soft_date: string;
    start_date: string;
    publication_date: string | null;
    effective_length: number;
    trail: TrailStep[];
    warnings: CalculationWarning[];
    rule_version: string;
}

/** Formats a plain `yyyy-MM-dd` date as `dd/MM/yyyy` without timezone shifts (deadline dates have no time of day). */
export function formatPlainDateBR(isoDate: string): string {
    const [year, month, day] = isoDate.split('-');
    if (!year || !month || !day) {
        return isoDate;
    }
    return `${day}/${month}/${year}`;
}

/** Days in a row that say the same thing, read as one line: "09/12 a 11/12/2026, 1º ao 3º dia útil". */
export interface TrailRun {
    kind: string;
    from: string;
    to: string;
    text: string;
    basis: string | null;
}

const LIST = new Intl.ListFormat('pt-BR', { type: 'conjunction' });

/** What a day's text shares with its neighbours: "º dia útil" after the ordinal, " — não contado" after "sábado". */
function sharedText({ kind, description }: TrailStep): string | null {
    if (kind === 'counted') return /^\d+(º dia .*)$/.exec(description)?.[1] ?? null;
    if (kind === 'skipped') return /^[^—]+( — [^—]+)$/.exec(description)?.[1] ?? description;
    return null;
}

function continues(last: TrailStep, step: TrailStep): boolean {
    const shared = sharedText(step);
    if (last.kind !== step.kind || last.legal_basis !== step.legal_basis) return false;
    return shared !== null && shared === sharedText(last);
}

function textOf(steps: TrailStep[]): string {
    const texts = [...new Set(steps.map((step) => step.description))];
    if (texts.length === 1) return texts[0];
    if (steps[0].kind === 'counted') return `${Number.parseInt(texts[0], 10)}º ao ${texts[texts.length - 1]}`;
    const shared = sharedText(steps[0]) as string;
    return LIST.format(texts.map((text) => text.slice(0, -shared.length))) + shared;
}

function runOf(steps: TrailStep[]): TrailRun {
    const dates = steps.map((step) => step.date).sort();
    const [{ kind, legal_basis }] = steps;
    return { kind, from: dates[0], to: dates[dates.length - 1], text: textOf(steps), basis: legal_basis };
}

/** The trail with its repeated days gathered. Every word is the server's; only the repetition goes. */
export function runsOf(trail: TrailStep[]): TrailRun[] {
    const groups: TrailStep[][] = [];
    for (const step of trail) {
        const current = groups[groups.length - 1];
        if (current && continues(current[current.length - 1], step)) current.push(step);
        else groups.push([step]);
    }
    return groups.map(runOf);
}

/** "09/12 a 11/12/2026"; the first year only when it is another one. */
export function dateRange(from: string, to: string): string {
    if (from === to) return formatPlainDateBR(from);
    const start = from.slice(0, 4) === to.slice(0, 4) ? formatPlainDateBR(from).slice(0, 5) : formatPlainDateBR(from);
    return `${start} a ${formatPlainDateBR(to)}`;
}
