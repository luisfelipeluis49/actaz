import { Head, Link } from '@inertiajs/react';

import { Notice } from '../../../../components/adm/AdmUi';
import { PageFlash } from '../../../../components/PageFlash';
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
import { CLOSING_PAGE, closingText } from '../../../../i18n/month-closing';
import { impostosPtBR as t, shortDate, TAX_SETTINGS } from '../../../../i18n/impostos';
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
    can_open_settings: boolean;
    /** The month is closed; `stored_estimate` when the amounts are those of the closing. */
    month_closed?: boolean;
    stored_estimate?: boolean;
    unreceived_2026?: Unreceived2026 | null;
    /** First day of the rules that ActaZ calculates. */
    rules_start: string;
    disclaimer: string;
}

function HeaderActions({ props }: { props: Props }) {
    return (
        <>
            {props.can_export && props.fiscal.regime !== null && (
                <a className={buttonClasses('secondary')} href={`${TAX_PAGE}/exportacao?month=${props.month}`}>
                    {t.exportCsv}
                </a>
            )}
            {props.can_open_settings && (
                <Link className={buttonClasses('secondary')} href={TAX_SETTINGS}>
                    {t.configLink}
                </Link>
            )}
        </>
    );
}

/** Where on the settings page the person fixes what a notice of this name says. */
const PLACES: Record<string, string> = {
    sem_aliquota_iss: 'iss',
    sem_resposta_reducao: 'nfse-ibscbs',
    iss_fixo_sem_valor: 'perfil/iss_fixed_per_professional_brl',
    simples_opcao_nao_informada: 'nfse-simples',
    simples_regime_caixa: 'regime',
    rbt12_historico_curto: 'perfil/rbt12_override_brl',
};

function FixLink({ of: name, props }: { of: string; props: Props }) {
    const place = PLACES[name];
    if (!place || !props.can_open_settings || props.selected) return null;
    return (
        <Link className="ax-focus-ring ml-1 rounded-control underline" href={`${TAX_SETTINGS}#${place}`}>
            {t.fix}
        </Link>
    );
}

function closedText({ stored_estimate: stored, computation }: Props) {
    if (!stored) return closingText.taxNoticePlain;
    return computation ? closingText.taxNotice : closingText.taxNoticeNone;
}

function ClosedNotice({ props }: { props: Props }) {
    if (!props.month_closed || props.selected) return null;
    return (
        <Notice tone="info" role="note">
            {closedText(props)}{' '}
            <Link className="ax-focus-ring rounded-control underline" href={`${CLOSING_PAGE}?month=${props.month}`}>
                {closingText.goToClosing}
            </Link>
        </Notice>
    );
}

function Report({ props, shown }: { props: Props; shown: Computation }) {
    return (
        <>
            <MonthPicker month={props.month} />
            {props.selected && <ViewingNotice sequence={props.selected.row.sequence} month={props.month} />}
            <ClosedNotice props={props} />
            <PeriodLine shown={shown} regApIbsCbsSn={props.selected ? null : props.fiscal.reg_ap_ibscbs_sn} />
            {shown.not_calculated && (
                <Notice tone="warning">
                    {t.notCalculated[shown.not_calculated]?.(shortDate(props.rules_start)) ?? shown.not_calculated}
                    <FixLink of={shown.not_calculated} props={props} />
                </Notice>
            )}
            {!props.selected && <UnreceivedNotice unreceived={props.unreceived_2026} />}
            {shown.warnings.map((warning) => (
                <Notice key={warning} tone="warning">
                    {t.warnings[warning] ?? warning}
                    <FixLink of={warning} props={props} />
                </Notice>
            ))}
            <TaxSummary shown={shown} untilToday={!props.selected && props.month === props.current_month} />
            <TaxLines
                lines={shown.lines}
                notCalculated={Boolean(shown.not_calculated)}
                twoBases={Boolean(shown.services_cents)}
            />
            <ConfirmSection
                month={props.month}
                confirmations={props.confirmations}
                computedSha256={props.computed_sha256}
                profileRevision={props.profile_revision}
                viewingSnapshot={Boolean(props.selected)}
                canManage={props.can_manage}
                canConfirm={props.can_confirm}
                notCalculated={Boolean(props.computation?.not_calculated)}
                monthClosed={Boolean(props.month_closed)}
            />
        </>
    );
}

/** A month that was closed while no estimate applied to the firm, or a firm without one. */
function NoReport({ props }: { props: Props }) {
    if (!props.month_closed || !props.stored_estimate) return <EmptyState title={t.notApplicable} />;
    return (
        <>
            <MonthPicker month={props.month} />
            <ClosedNotice props={props} />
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
            actions={(props.can_export || props.can_open_settings) && <HeaderActions props={props} />}
        >
            <Head title={`${t.pageTitle} — ActaZ`} />
            <div className="space-y-6">
                <PageFlash className="" />
                <Notice tone="warning" role="note" className="font-semibold">
                    {t.disclaimer}
                </Notice>
                {applicable ? <Report props={props} shown={shown} /> : <NoReport props={props} />}
            </div>
        </ErpLayout>
    );
}
