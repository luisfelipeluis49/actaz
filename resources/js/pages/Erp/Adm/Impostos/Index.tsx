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
    type Unreceived2026,
    UnreceivedNotice,
    ViewingNotice,
} from '../../../../components/adm/impostos/TaxReport';
import { buttonClasses, EmptyState } from '../../../../components/ui';
import { impostosPtBR as t, shortDate } from '../../../../i18n/impostos';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { name: string };
    month: string;
    current_month: string;
    fiscal: { regime: string | null; reg_ap_ibscbs_sn?: string | null };
    computation: Computation | null;
    computed_sha256: string | null;
    profile_revision: number | null;
    confirmations: Confirmation[];
    selected: { row: Confirmation; computed: Computation } | null;
    can_manage: boolean;
    can_export: boolean;
    can_confirm: boolean;
    unreceived_2026?: Unreceived2026 | null;
    /** First day of the rules that ActaZ calculates. */
    rules_start: string;
    disclaimer: string;
}

function HeaderActions({ props }: { props: Props }) {
    return (
        <>
            {props.can_export && (
                <a className={buttonClasses('secondary')} href={`${TAX_PAGE}/exportacao?month=${props.month}`}>
                    {t.exportCsv}
                </a>
            )}
            {props.can_manage && (
                <Link className={buttonClasses('secondary')} href={`${TAX_PAGE}/config`}>
                    {t.configLink}
                </Link>
            )}
        </>
    );
}

function Report({ props, shown }: { props: Props; shown: Computation }) {
    return (
        <>
            <MonthPicker month={props.month} />
            {props.selected && <ViewingNotice sequence={props.selected.row.sequence} month={props.month} />}
            <PeriodLine shown={shown} regApIbsCbsSn={props.selected ? null : props.fiscal.reg_ap_ibscbs_sn} />
            {shown.not_calculated && (
                <Notice tone="warning">
                    {t.notCalculated[shown.not_calculated]?.(shortDate(props.rules_start)) ?? shown.not_calculated}
                </Notice>
            )}
            {!props.selected && <UnreceivedNotice unreceived={props.unreceived_2026} />}
            {shown.warnings.map((warning) => (
                <Notice key={warning} tone="warning">
                    {t.warnings[warning] ?? warning}
                </Notice>
            ))}
            <TaxSummary shown={shown} />
            <TaxLines lines={shown.lines} notCalculated={Boolean(shown.not_calculated)} />
            <ConfirmSection
                month={props.month}
                confirmations={props.confirmations}
                computedSha256={props.computed_sha256}
                profileRevision={props.profile_revision}
                viewingSnapshot={Boolean(props.selected)}
                canManage={props.can_manage}
                canConfirm={props.can_confirm}
                notCalculated={Boolean(props.computation?.not_calculated)}
            />
        </>
    );
}

export default function ImpostosIndex(props: Props) {
    const shown = props.selected?.computed ?? props.computation;
    const applicable = props.fiscal.regime !== null && shown !== null;
    return (
        <ErpLayout
            firmName={props.firm.name}
            title={t.pageTitle}
            description={t.intro}
            actions={applicable && (props.can_export || props.can_manage) && <HeaderActions props={props} />}
        >
            <Head title={`${t.pageTitle} — ActaZ`} />
            <div className="space-y-6">
                <PageFlash className="" />
                <Notice tone="warning" role="note" className="font-semibold">
                    {t.disclaimer}
                </Notice>
                {applicable ? <Report props={props} shown={shown} /> : <EmptyState title={t.notApplicable} />}
            </div>
        </ErpLayout>
    );
}
