import { Head } from '@inertiajs/react';

import FilingNotices from '../../../../components/law/filing/FilingNotices';
import NewPackageDialog from '../../../../components/law/filing/NewPackageDialog';
import PackagesFilters from '../../../../components/law/filing/PackagesFilters';
import PackagesTable from '../../../../components/law/filing/PackagesTable';
import type {
    CaseCandidate,
    OptionItem,
    PackageFilters,
    PackageSummaryRow,
} from '../../../../components/law/filing/types';
import { filingText as t } from '../../../../i18n/filingPackages';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    packages: PackageSummaryRow[];
    filters: PackageFilters;
    cases: CaseCandidate[];
    petition_kinds: OptionItem[];
    statuses: OptionItem[];
    can_manage: boolean;
}

/** Assisted court filing (#212): every package the user may see, with filters and the create dialog. */
export default function Index({ firm, packages, filters, cases, petition_kinds, statuses, can_manage }: Props) {
    return (
        <ErpLayout
            firmName={firm.name}
            title={t.pageTitle}
            description={t.intro}
            actions={
                can_manage && (
                    /* The dialog reads its case once: a new filter gives it a new form. */
                    <NewPackageDialog
                        key={filters.case_id ?? 'all'}
                        cases={cases}
                        kinds={petition_kinds}
                        defaultCaseId={filters.case_id}
                    />
                )
            }
        >
            <Head title={`${t.pageTitle} — ActaZ`} />
            <FilingNotices />
            <PackagesFilters filters={filters} statuses={statuses} cases={cases} />
            <PackagesTable packages={packages} />
        </ErpLayout>
    );
}
