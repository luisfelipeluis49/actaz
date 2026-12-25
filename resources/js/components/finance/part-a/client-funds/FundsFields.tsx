import type { ReactNode } from 'react';

import { clientFundsText as text } from '../../../../i18n/client-funds';
import { requiresClientFundAccountConfirmation } from '../../../../lib/client-fund-account-warning.js';
import { FormField, Notice, Select } from '../../../ui';
import { type Account, accountKindLabel, type Case, type Client } from './funds-types';

/** What the server refused and no field of the form shows. */
export function Refusals({ errors, shown }: { errors: Partial<Record<string, string>>; shown: string[] }) {
    const others = Object.entries(errors).filter(([field, message]) => message && !shown.includes(field));
    if (others.length === 0) return null;
    return (
        <Notice tone="danger" role="alert" className="col-span-full">
            {others.map(([, message]) => message).join(' ')}
        </Notice>
    );
}

type SelectFieldProps = {
    label: ReactNode;
    value: string;
    onChange: (value: string) => void;
    required?: boolean;
    className?: string;
    children: ReactNode;
};

/** Labelled native select bound to a controlled value. */
export function SelectField({ label, value, onChange, required, className, children }: SelectFieldProps) {
    return (
        <FormField label={label} className={className}>
            <Select required={required} value={value} onChange={(event) => onChange(event.target.value)}>
                {children}
            </Select>
        </FormField>
    );
}

export function ClientSelect({
    clients,
    value,
    onChange,
}: {
    clients: Client[];
    value: string;
    onChange: (value: string) => void;
}) {
    return (
        <SelectField label={text.client} required value={value} onChange={onChange}>
            <option value="">{text.select}</option>
            {clients.map((client) => (
                <option key={client.id} value={client.id}>
                    {client.name}
                </option>
            ))}
        </SelectField>
    );
}

type CaseSelectProps = {
    cases: Case[];
    contactId: string;
    value: string;
    emptyLabel: string;
    onChange: (value: string) => void;
};

/** Optional case of the selected client. */
export function CaseSelect({ cases, contactId, value, emptyLabel, onChange }: CaseSelectProps) {
    return (
        <SelectField label={text.caseOptional} value={value} onChange={onChange}>
            <option value="">{emptyLabel}</option>
            {cases
                .filter((item) => item.contact_id === Number(contactId))
                .map((item) => (
                    <option key={item.id} value={item.id}>
                        {item.reference}
                    </option>
                ))}
        </SelectField>
    );
}

type AccountSelectProps = {
    label: ReactNode;
    accounts: Account[];
    value: string;
    onChange: (value: string) => void;
    /** Show "name · kind" and the transit-account warning (custody accounts). */
    custody?: boolean;
    /** Account whose kind drives the warning (kept separately, as in the original page). */
    warnAccountId?: string;
    className?: string;
};

/** Required select of the firm's active accounts. */
export function AccountSelect({
    label,
    accounts,
    value,
    onChange,
    custody,
    warnAccountId,
    className,
}: AccountSelectProps) {
    const warnKind = accounts.find((account) => account.id === Number(warnAccountId))?.kind ?? '';
    return (
        <FormField
            label={label}
            className={className}
            hint={
                custody && requiresClientFundAccountConfirmation(warnKind) ? (
                    <span className="text-warning">{text.transitAccountWarning}</span>
                ) : undefined
            }
        >
            <Select required value={value} onChange={(event) => onChange(event.target.value)}>
                <option value="">{text.select}</option>
                {accounts
                    .filter((account) => account.active)
                    .map((account) => (
                        <option key={account.id} value={account.id}>
                            {custody ? `${account.name} · ${accountKindLabel(account.kind) ?? ''}` : account.name}
                        </option>
                    ))}
            </Select>
        </FormField>
    );
}
