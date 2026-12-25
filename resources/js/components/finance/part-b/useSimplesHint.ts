import { createContext, useContext } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { brDate } from './invoicing-types';

/** The first day of the tax rules of 2027, as `YYYY-MM-DD`: the invoicing page provides it. */
export const RulesStart = createContext('');

/** What it means that a client is in Simples, which depends on the day the invoice is issued. */
export function useSimplesHint(): string {
    return text.clientSimplesHint(brDate(useContext(RulesStart)));
}
