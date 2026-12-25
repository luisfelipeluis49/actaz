import type { ComponentType, ReactNode } from 'react';

type Shell = ComponentType<{ children: ReactNode }>;

/** Pages rendered without the shell: printable documents, the public client views and one page without shared props. */
const STANDALONE = new Set([
    'Erp/Finance/InvoiceClient',
    'Erp/Crm/Proposals/Print',
    'Erp/Finance/ClientFundPrint',
    'Erp/Law/FilingPackages/AnswerNotSaved',
]);

let shell: Shell | undefined;

/** Called by ErpShell as it loads: every ERP page brings it through ErpLayout. */
export function registerShell(component: Shell): void {
    shell = component;
}

/**
 * Inertia default-layout resolver: the persistent shell for every ERP page except printables. It
 * holds no import of the shell, so the public site never downloads it.
 */
export function erpLayoutFor(name: string): Shell | undefined {
    return name.startsWith('Erp/') && !STANDALONE.has(name) ? shell : undefined;
}
