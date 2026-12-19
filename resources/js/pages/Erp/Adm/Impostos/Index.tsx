import { Head, Link } from '@inertiajs/react';

import { Notice, PageFlash } from '../../../../components/adm/AdmUi';
import {
    type Computation,
    type Confirmation,
    ConfirmSection,
    MonthPicker,
    PeriodLine,
    TAX_PAGE,
    TaxLines,
    TaxSummary,
    ViewingNotice,
} from '../../../../components/adm/impostos/TaxReport';
import { buttonClasses } from '../../../../components/ui';
import { impostosPtBR as t } from '../../../../i18n/impostos';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    month: string;
    current_month: string;
    fiscal: { regime: string | null };
    computation: Computation | null;
    computed_sha256: string | null;
    profile_revision: number | null;
    confirmations: Confirmation[];
    selected: { row: Confirmation; computed: Computation } | null;
    can_manage: boolean;
    can_export: boolean;
    can_confirm: boolean;
    disclaimer: string;
}

function Toolbar({ month, canExport, canManage }: { month: string; canExport: boolean; canManage: boolean }) {
    return (
        <div className="mb-4 flex flex-wrap items-end gap-3">
            <MonthPicker month={month} />
            {canExport && (
                <a className={buttonClasses('secondary')} href={`${TAX_PAGE}/exportacao?month=${month}`}>
                    {t.exportCsv}
                </a>
            )}
            {canManage && (
                <Link className={buttonClasses('secondary')} href={`${TAX_PAGE}/config`}>
                    {t.configLink}
                </Link>
            )}
        </div>
    );
}

function Report({ props, shown }: { props: Props; shown: Computation }) {
    return (
        <>
            <Toolbar month={props.month} canExport={props.can_export} canManage={props.can_manage} />
            {props.selected && <ViewingNotice sequence={props.selected.row.sequence} month={props.month} />}
            <PeriodLine shown={shown} />
            {shown.warnings.map((warning) => (
                <Notice key={warning} tone="warning" className="mb-2">
                    {t.warnings[warning] ?? warning}
                </Notice>
            ))}
            <TaxSummary shown={shown} />
            <TaxLines lines={shown.lines} />
            <ConfirmSection
                month={props.month}
                confirmations={props.confirmations}
                computedSha256={props.computed_sha256}
                profileRevision={props.profile_revision}
                viewingSnapshot={Boolean(props.selected)}
                canManage={props.can_manage}
                canConfirm={props.can_confirm}
            />
        </>
    );
}

export default function ImpostosIndex(props: Props) {
    const shown = props.selected?.computed ?? props.computation;
    return (
        <ErpLayout firmName={props.firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            <PageFlash />
            <Notice tone="warning" role="note" className="mb-3 font-semibold">
                {t.disclaimer}
            </Notice>
            <p className="mb-4 max-w-3xl text-sm text-foreground-muted">{t.intro}</p>
            {props.fiscal.regime === null || shown === null ? (
                <p className="rounded-card border border-border bg-surface px-4 py-6 text-sm text-foreground-muted">
                    {t.notApplicable}
                </p>
            ) : (
                <Report props={props} shown={shown} />
            )}
        </ErpLayout>
    );
}
