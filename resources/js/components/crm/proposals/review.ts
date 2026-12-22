import type { Assessment, Terms } from './types';

export const blocksOf = ({ findings }: Assessment) => findings.filter(({ severity }) => severity === 'BLOCK');
export const warningsOf = ({ findings }: Assessment) => findings.filter(({ severity }) => severity === 'WARN');

const written = (text: string) => text.trim() !== '';

/** Terms the rules only ask to be filled, by the code the server gives them. */
const FILLED: Record<string, (terms: Terms) => boolean> = {
    object: ({ object }) => written(object),
    scope: ({ scope, instance }) => scope === 'all' || (scope === 'specific' && written(instance)),
    payment: ({ payment }) => written(payment),
    expenses: ({ expenses_included }) => expenses_included !== null,
    court_costs: ({ court_costs_included }) => court_costs_included !== null,
    settlement: ({ settlement }) => written(settlement),
    sucumbencia: ({ sucumbencia }) => written(sucumbencia),
    adjustment_termination: ({ adjustment_termination }) => written(adjustment_termination),
    validity_days: ({ validity_days }) => validity_days !== null,
};

/** Findings about the people named in the proposal, which no field of the draft settles. */
const PEOPLE = ['client', 'oab'];

const isAboutFees = ({ code }: { code: string }) => !(code in FILLED) && !PEOPLE.includes(code);

/**
 * The review while the draft has changes: the fees as they were asked again, and what the saved
 * review still misses. A term leaves the list as soon as it is answered on the screen.
 */
export function reviewOnScreen(saved: Assessment, fees: Assessment, terms: Terms): Assessment {
    const missing = saved.findings.filter((finding) => !isAboutFees(finding) && !FILLED[finding.code]?.(terms));
    return { ...fees, findings: [...fees.findings.filter(isAboutFees), ...missing] };
}
