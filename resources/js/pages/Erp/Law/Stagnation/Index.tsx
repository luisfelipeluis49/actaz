import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';

import { buttonClasses } from '@/components/ui';

import Pagination, { type PaginatorLink } from '../../../../components/erp/Pagination';
import FlashStatus from '../../../../components/law/cases/FlashStatus';
import DismissDialog from '../../../../components/stagnation/DismissDialog';
import StagnationFilters, { type StagnationFilterValues } from '../../../../components/stagnation/StagnationFilters';
import StagnationTable from '../../../../components/stagnation/StagnationTable';
import type { StagnationAlertRow } from '../../../../components/stagnation/types';
import { stagnationStrings as t } from '../../../../i18n/stagnation';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    alerts: { data: StagnationAlertRow[]; links: PaginatorLink[]; total: number };
    filters: StagnationFilterValues;
    practice_areas: { value: string; label: string }[];
    can_manage_rules: boolean;
    today: string;
}

export default function StagnationIndex({ firm, alerts, filters, practice_areas, can_manage_rules, today }: Props) {
    const [dismissing, setDismissing] = useState<StagnationAlertRow | null>(null);
    const areaLabel = (slug: string | null) => practice_areas.find((a) => a.value === slug)?.label ?? slug ?? '—';

    return (
        <ErpLayout firmName={firm.name} title={t.title}>
            <Head title={`${t.title} — ActaZ`} />
            <FlashStatus />
            <div className="mb-4 flex flex-wrap items-start justify-between gap-4">
                <p className="max-w-3xl text-sm text-foreground-muted">{t.intro}</p>
                {can_manage_rules && (
                    <Link href="/erp/juridico/processos-parados/regras" className={buttonClasses('secondary')}>
                        {t.rulesLink}
                    </Link>
                )}
            </div>
            <StagnationFilters filters={filters} practiceAreas={practice_areas} />
            <StagnationTable rows={alerts.data} total={alerts.total} areaLabel={areaLabel} onDismiss={setDismissing} />
            <div className="mt-4">
                <Pagination links={alerts.links} />
            </div>
            {dismissing && <DismissDialog alert={dismissing} today={today} onClose={() => setDismissing(null)} />}
        </ErpLayout>
    );
}
