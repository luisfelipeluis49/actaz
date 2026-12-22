import { Head, Link } from '@inertiajs/react';
import { useState } from 'react';

import { AskAssistant } from '@/components/assistant/AskAssistant';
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

/** General wording only: the prompt never carries case data. */
const NEXT_STEPS_PROMPT = 'Quais processos estão parados há mais tempo e que providência você sugere para cada um?';

function HeaderActions({ canManageRules }: { canManageRules: boolean }) {
    return (
        <>
            <AskAssistant prompt={NEXT_STEPS_PROMPT} context={null} size="md">
                Sugerir providências
            </AskAssistant>
            {canManageRules && (
                <Link href="/erp/juridico/processos-parados/regras" className={buttonClasses('secondary')}>
                    {t.rulesLink}
                </Link>
            )}
        </>
    );
}

export default function StagnationIndex({ firm, alerts, filters, practice_areas, can_manage_rules, today }: Props) {
    const [dismissing, setDismissing] = useState<StagnationAlertRow | null>(null);
    const areaLabel = (slug: string | null) => practice_areas.find((a) => a.value === slug)?.label ?? slug ?? '—';

    return (
        <ErpLayout
            firmName={firm.name}
            title={t.title}
            description={t.intro}
            actions={<HeaderActions canManageRules={can_manage_rules} />}
        >
            <Head title={`${t.title} — ActaZ`} />
            <div className="space-y-6">
                <FlashStatus className="" />
                <StagnationFilters filters={filters} practiceAreas={practice_areas} />
                <StagnationTable
                    rows={alerts.data}
                    total={alerts.total}
                    areaLabel={areaLabel}
                    onDismiss={setDismissing}
                />
                <Pagination links={alerts.links} />
            </div>
            {dismissing && <DismissDialog alert={dismissing} today={today} onClose={() => setDismissing(null)} />}
        </ErpLayout>
    );
}
