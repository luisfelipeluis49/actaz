import { router } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { vencimentosStrings as t } from '../../../i18n/vencimentos';
import { Button, buttonClasses, FormField, Select } from '../../ui';
import type { CaseOption, KindOption, Member, ObligationFilters } from './types';

function useFilterState(filters: ObligationFilters) {
    const [status, setStatus] = useState(filters.status ?? 'aberta');
    const [kind, setKind] = useState(filters.kind ?? '');
    const [responsible, setResponsible] = useState(filters.responsible ?? '');
    const [legalCase, setLegalCase] = useState(filters.case ?? '');

    const query: Record<string, string> = { status };
    if (kind) query.kind = kind;
    if (responsible) query.responsible = responsible;
    if (legalCase) query.case = legalCase;

    const apply = (event: FormEvent) => {
        event.preventDefault();
        router.get('/erp/juridico/vencimentos', query, { preserveState: true });
    };
    const exportHref = `/erp/juridico/vencimentos/exportar.csv?${new URLSearchParams(query).toString()}`;
    return {
        status,
        setStatus,
        kind,
        setKind,
        responsible,
        setResponsible,
        legalCase,
        setLegalCase,
        apply,
        exportHref,
    };
}

type FilterState = ReturnType<typeof useFilterState>;

function KindAndResponsible({ s, kinds, members }: { s: FilterState; kinds: KindOption[]; members: Member[] }) {
    return (
        <>
            <FormField id="ob-kind" label={t.filters.kind}>
                <Select value={s.kind} onChange={(e) => s.setKind(e.target.value)}>
                    <option value="">{t.filters.anyKind}</option>
                    {kinds.map((kind) => (
                        <option key={kind.value} value={kind.value}>
                            {kind.label}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField id="ob-responsible" label={t.filters.responsible}>
                <Select value={s.responsible} onChange={(e) => s.setResponsible(e.target.value)}>
                    <option value="">{t.filters.anyResponsible}</option>
                    <option value="me">{t.filters.me}</option>
                    <option value="none">{t.filters.none}</option>
                    {members.map((member) => (
                        <option key={member.id} value={String(member.id)}>
                            {member.name}
                        </option>
                    ))}
                </Select>
            </FormField>
        </>
    );
}

function CaseAndStatus({ s, cases }: { s: FilterState; cases: CaseOption[] }) {
    return (
        <>
            <FormField id="ob-case" label={t.filters.case}>
                <Select value={s.legalCase} onChange={(e) => s.setLegalCase(e.target.value)}>
                    <option value="">{t.filters.anyCase}</option>
                    {cases.map((item) => (
                        <option key={item.id} value={String(item.id)}>
                            {item.label}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField id="ob-status" label={t.filters.status}>
                <Select value={s.status} onChange={(e) => s.setStatus(e.target.value)}>
                    <option value="aberta">{t.filters.open}</option>
                    <option value="todas">{t.filters.all}</option>
                </Select>
            </FormField>
        </>
    );
}

/** Intro, CSV export (of the filters as currently chosen) and the filter form. */
export function ObligationFilterBar({
    filters,
    kinds,
    members,
    cases,
}: {
    filters: ObligationFilters;
    kinds: KindOption[];
    members: Member[];
    cases: CaseOption[];
}) {
    const s = useFilterState(filters);
    return (
        <>
            <div className="mb-4 flex flex-wrap items-start justify-between gap-4">
                <p className="max-w-3xl text-sm text-foreground-muted">{t.intro}</p>
                <a href={s.exportHref} className={buttonClasses('secondary')}>
                    {t.exportCsv}
                </a>
            </div>
            <form
                onSubmit={s.apply}
                aria-label={t.filters.label}
                className="mb-4 flex flex-wrap items-end gap-3 rounded-card border border-border bg-surface p-4"
            >
                <KindAndResponsible s={s} kinds={kinds} members={members} />
                <CaseAndStatus s={s} cases={cases} />
                <Button type="submit">{t.filters.apply}</Button>
            </form>
        </>
    );
}
