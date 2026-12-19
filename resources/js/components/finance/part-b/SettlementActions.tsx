import { Link } from '@inertiajs/react';

import { financeTitleText as titlesText } from '../../../i18n/finance';
import { buttonClasses } from '../../ui';
import { ChargesSettingsForm, RemindersForm } from './CollectionForms';
import { useSettlement } from './settlement-preview';
import { CancelTitleForm, SettlementForm, SettlementHistory } from './SettlementForm';
import {
    type ChargeConfig,
    type ChargePreview,
    type FinanceTitle,
    isOpen,
    type Reminder,
    type Settlement,
    type TitleAccount,
} from './titles-types';

export type SettlementActionsProps = {
    title: FinanceTitle;
    accounts: TitleAccount[];
    settlements: Settlement[];
    chargeConfig?: ChargeConfig;
    reminders: Reminder[];
    chargePreview?: ChargePreview;
    previewDate: string;
    canManage: boolean;
};

export function SettlementActions(props: SettlementActionsProps) {
    const { title, accounts, settlements, canManage } = props;
    const state = useSettlement(props);
    const current = settlements.filter((item) => item.title_id === title.id);
    const hasActiveSettlement = current.some((item) => !item.reversed);
    return (
        <div className="grid min-w-[250px] gap-3">
            {current.map((item) => (
                <SettlementHistory key={item.id} item={item} canManage={canManage} />
            ))}
            {canManage && title.kind === 'receber' && isOpen(title) && (
                <Link className={buttonClasses('secondary')} href={`/erp/financeiro/cobrancas?title_id=${title.id}`}>
                    {titlesText.generateCharge}
                </Link>
            )}
            {canManage && isOpen(title) && <SettlementForm title={title} accounts={accounts} state={state} />}
            {canManage && title.status !== 'cancelado' && !hasActiveSettlement && (
                <CancelTitleForm titleId={title.id} />
            )}
            {canManage && title.kind === 'receber' && (
                <div className="grid gap-3 rounded-control border border-border bg-surface p-3">
                    <ChargesSettingsForm titleId={title.id} chargeConfig={props.chargeConfig} />
                    <RemindersForm title={title} reminders={props.reminders} />
                </div>
            )}
        </div>
    );
}
