import type { CaseOption } from './hours';

/**
 * The report is about one case, which the server names only by its number. The pages that know the
 * names leave them here: in memory alone, since the name of a sealed case is never stored.
 */
const names = new Map<number, string>();
let shown: number | undefined;

export const rememberCases = (cases: CaseOption[]) => cases.forEach(({ id, title }) => names.set(id, title));
export const nameOfCase = (id: number) => names.get(id);

/** The case the report goes back to: the last one it showed. */
export const lastReported = () => shown;
export const rememberReport = (id: number) => {
    shown = id;
};
