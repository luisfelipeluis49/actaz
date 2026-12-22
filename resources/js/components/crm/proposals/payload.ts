import type { Terms } from './types';

const isBlank = (value: unknown) => typeof value === 'string' && value.trim() === '';

/**
 * The server takes a blank text for a missing answer and refuses the whole request. A clause that is
 * left out counts as blank there, so a draft can be saved before every clause is written.
 */
export const withoutBlanks = (terms: Terms): Partial<Terms> =>
    Object.fromEntries(Object.entries(terms).filter(([, value]) => !isBlank(value)));
