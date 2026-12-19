import type { FormEvent } from 'react';

import { reportsText } from '../../../i18n/relatorios';
import { Button, Card, cn, FormField, Input, Select } from '../../ui';
import { tabLabel } from './format';

export const REPORTS_PATH = '/erp/relatorios';

/** Tab links: plain anchors so each report keeps its own full-page URL. */
export function ReportTabs({ tabs, tab, suffix }: { tabs: string[]; tab: string; suffix: string }) {
    return (
        <nav aria-label={reportsText.tabsLabel}>
            <ul className="flex flex-wrap gap-2">
                {tabs.map((key) => {
                    const active = key === tab;
                    return (
                        <li key={key}>
                            <a
                                href={`${REPORTS_PATH}?aba=${key}&${suffix}`}
                                aria-current={active ? 'page' : undefined}
                                className={cn(
                                    'ax-focus-ring inline-block rounded-control px-3 py-1.5 text-sm font-medium',
                                    active
                                        ? 'bg-primary text-primary-foreground'
                                        : 'border border-border-strong bg-surface text-foreground hover:bg-surface-subtle',
                                )}
                            >
                                {tabLabel(key)}
                            </a>
                        </li>
                    );
                })}
            </ul>
        </nav>
    );
}

export interface FilterData {
    de: string;
    ate: string;
    responsavel: string;
}

interface FormProps {
    data: FilterData;
    setData: <K extends keyof FilterData>(key: K, value: FilterData[K]) => void;
    errors: Record<string, string | undefined>;
    usesResponsible: boolean;
    members: { id: number; name: string }[];
    onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}

function MonthFields({ data, setData, errors }: Pick<FormProps, 'data' | 'setData' | 'errors'>) {
    return (
        <>
            <FormField id="relatorio-de" label={reportsText.from} error={errors.de}>
                <Input name="de" type="month" value={data.de} onChange={(e) => setData('de', e.target.value)} />
            </FormField>
            <FormField id="relatorio-ate" label={reportsText.to} error={errors.ate}>
                <Input name="ate" type="month" value={data.ate} onChange={(e) => setData('ate', e.target.value)} />
            </FormField>
        </>
    );
}

function ResponsibleField({ data, setData, usesResponsible, members }: Omit<FormProps, 'errors' | 'onSubmit'>) {
    return (
        <FormField
            id="relatorio-responsavel"
            label={reportsText.responsible}
            hint={usesResponsible ? undefined : reportsText.notAvailable}
        >
            <Select
                name="responsavel"
                value={data.responsavel}
                onChange={(e) => setData('responsavel', e.target.value)}
                disabled={!usesResponsible}
            >
                <option value="">{reportsText.allMembers}</option>
                {members.map((member) => (
                    <option key={member.id} value={member.id}>
                        {member.name}
                    </option>
                ))}
            </Select>
        </FormField>
    );
}

/** Period and responsible filters: a dense form on a solid card. */
export function ReportFilterForm({ onSubmit, ...fields }: FormProps) {
    return (
        <Card>
            <form onSubmit={onSubmit} noValidate className="grid gap-4 p-4 sm:grid-cols-2 lg:grid-cols-4">
                <fieldset className="contents">
                    <legend className="sr-only">{reportsText.filters}</legend>
                    <MonthFields data={fields.data} setData={fields.setData} errors={fields.errors} />
                    <ResponsibleField
                        data={fields.data}
                        setData={fields.setData}
                        usesResponsible={fields.usesResponsible}
                        members={fields.members}
                    />
                    <div className="flex items-end">
                        <Button type="submit">{reportsText.apply}</Button>
                    </div>
                </fieldset>
            </form>
        </Card>
    );
}
