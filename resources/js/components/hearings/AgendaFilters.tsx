import { Link, router } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useState } from 'react';

import { Button, buttonClasses, Card, FormField, Input, Select } from '@/components/ui';

import { examinationStatusLabels, hearingStatusLabels, hearingStrings as t } from '../../i18n/hearings';
import type { CaseOption, MemberOption } from './types';

export interface AgendaFilterValues {
    kind: string | null;
    status: string | null;
    responsible_user_id: number | null;
    legal_case_id: number | null;
    from: string | null;
    to: string | null;
}

type Values = {
    kind: string;
    status: string;
    responsible_user_id: string;
    legal_case_id: string;
    from: string;
    to: string;
};
type Set = (key: keyof Values) => (value: string) => void;

const STATUS_OPTIONS = Object.entries({ ...hearingStatusLabels, ...examinationStatusLabels }).map(([value, label]) => ({
    value,
    label,
}));

interface Props {
    filters: AgendaFilterValues;
    period: { start: string; end: string };
    cases: CaseOption[];
    members: MemberOption[];
    /** "Nova audiência" / "Nova perícia" buttons, shown with the manage permission. */
    actions?: ReactNode;
}

function useAgendaFilters(filters: AgendaFilterValues, period: Props['period']) {
    const [values, setValues] = useState<Values>({
        kind: filters.kind ?? 'all',
        status: filters.status ?? '',
        responsible_user_id: filters.responsible_user_id ? String(filters.responsible_user_id) : '',
        legal_case_id: filters.legal_case_id ? String(filters.legal_case_id) : '',
        from: period.start,
        to: period.end,
    });
    const apply = (event: FormEvent) => {
        event.preventDefault();
        const query = Object.fromEntries(Object.entries(values).filter(([, value]) => value !== '' && value !== 'all'));
        router.get('/erp/juridico/audiencias-pericias', query, { preserveState: true });
    };
    const set: Set = (key) => (value) => setValues((current) => ({ ...current, [key]: value }));
    return { values, set, apply };
}

function KindAndStatus({ values, set }: { values: Values; set: Set }) {
    return (
        <>
            <FormField id="agenda-filter-kind" label={t.filters.kind}>
                <Select value={values.kind} onChange={(e) => set('kind')(e.target.value)}>
                    <option value="all">{t.filters.all}</option>
                    <option value="hearing">{t.filters.hearing}</option>
                    <option value="expert_examination">{t.filters.examination}</option>
                </Select>
            </FormField>
            <FormField id="agenda-filter-status" label={t.filters.status}>
                <Select
                    value={values.status}
                    onChange={(e) => set('status')(e.target.value)}
                    placeholder={t.filters.anyStatus}
                    options={STATUS_OPTIONS}
                />
            </FormField>
        </>
    );
}

function WhoAndWhich({ values, set, cases, members }: { values: Values; set: Set } & Pick<Props, 'cases' | 'members'>) {
    const caseOptions = cases.map((c) => ({
        value: String(c.id),
        label: c.case_number ? `${c.case_number} — ${c.title}` : c.title,
    }));
    return (
        <>
            <FormField id="agenda-filter-responsible" label={t.filters.responsible}>
                <Select
                    value={values.responsible_user_id}
                    onChange={(e) => set('responsible_user_id')(e.target.value)}
                    placeholder={t.filters.anyone}
                    options={members.map((m) => ({ value: String(m.id), label: m.name }))}
                />
            </FormField>
            <FormField id="agenda-filter-case" label={t.filters.case}>
                <Select
                    value={values.legal_case_id}
                    onChange={(e) => set('legal_case_id')(e.target.value)}
                    placeholder={t.filters.anyCase}
                    options={caseOptions}
                />
            </FormField>
        </>
    );
}

function PeriodFields({ values, set }: { values: Values; set: Set }) {
    return (
        <>
            <FormField id="agenda-filter-from" label={t.filters.from}>
                <Input type="date" value={values.from} onChange={(e) => set('from')(e.target.value)} />
            </FormField>
            <FormField id="agenda-filter-to" label={t.filters.to}>
                <Input type="date" value={values.to} onChange={(e) => set('to')(e.target.value)} />
            </FormField>
        </>
    );
}

/** Kind, status, responsible, case and period filters for the hearings & examinations agenda (#30). */
export default function AgendaFilters({ filters, period, cases, members, actions }: Props) {
    const { values, set, apply } = useAgendaFilters(filters, period);
    return (
        <Card as="div" className="mb-6 p-4">
            <form onSubmit={apply} aria-label={t.filters.legend}>
                <fieldset className="grid gap-3 md:grid-cols-3 xl:grid-cols-6">
                    <legend className="sr-only">{t.filters.legend}</legend>
                    <KindAndStatus values={values} set={set} />
                    <WhoAndWhich values={values} set={set} cases={cases} members={members} />
                    <PeriodFields values={values} set={set} />
                </fieldset>
                <div className="mt-3 flex flex-wrap gap-2">
                    <Button type="submit">{t.filters.apply}</Button>
                    <Link href="/erp/juridico/audiencias-pericias" className={buttonClasses('secondary')}>
                        {t.filters.clear}
                    </Link>
                    {actions}
                </div>
            </form>
        </Card>
    );
}
