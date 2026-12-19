import { Head, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { CorrectionPanel } from '../../../../components/calculadoras/CorrectionPanel';
import { FeePanel } from '../../../../components/calculadoras/FeePanel';
import { InstallmentPanel } from '../../../../components/calculadoras/InstallmentPanel';
import { SeverancePanel } from '../../../../components/calculadoras/SeverancePanel';
import type { CalcResult } from '../../../../components/calculadoras/types';
import { Notice } from '../../../../components/law/tools/Notice';
import { Tab, TabList, TabPanel, Tabs } from '../../../../components/ui';
import { calculatorsPtBR as t } from '../../../../i18n/calculadoras';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    tab: string;
    result: CalcResult | null;
}

const TABS = ['correcao', 'verbas', 'honorarios', 'parcelas'] as const;
type Tab = (typeof TABS)[number];

const TAB_BY_KIND: Record<CalcResult['kind'], Tab> = {
    correction: 'correcao',
    severance: 'verbas',
    fee: 'honorarios',
    installments: 'parcelas',
};

const PANELS: Record<Tab, (props: { result: CalcResult | null }) => React.ReactNode> = {
    correcao: CorrectionPanel,
    verbas: SeverancePanel,
    honorarios: FeePanel,
    parcelas: InstallmentPanel,
};

function CalcPanels({ active, result }: { active: Tab; result: CalcResult | null }) {
    const shown = result ? TAB_BY_KIND[result.kind] : null;
    return (
        <>
            {TABS.map((key) => {
                const Panel = PANELS[key];
                return (
                    <TabPanel key={key} value={key} className="pt-4">
                        {active === key && <Panel result={shown === key ? result : null} />}
                    </TabPanel>
                );
            })}
        </>
    );
}

export default function CalculadorasIndex({ firm, tab, result }: Props) {
    const { errors } = usePage<{ errors?: Record<string, string> }>().props;
    const initial: Tab = (TABS as readonly string[]).includes(tab) ? (tab as Tab) : 'correcao';
    const [active, setActive] = useState<Tab>(initial);
    const errorMessages = errors ? Object.values(errors) : [];
    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            <p className="mb-4 max-w-3xl text-sm text-foreground-muted">{t.intro}</p>
            <Notice tone="warning" className="mb-4">
                {t.legalPending}
            </Notice>
            {errorMessages.length > 0 && (
                <Notice tone="danger" role="alert" className="mb-4">
                    {errorMessages.join(' ')}
                </Notice>
            )}
            <Tabs value={active} onValueChange={(value) => setActive(value as Tab)}>
                <TabList label={t.pageTitle}>
                    {TABS.map((key) => (
                        <Tab key={key} value={key}>
                            {t.tabs[key]}
                        </Tab>
                    ))}
                </TabList>
                <CalcPanels active={active} result={result} />
            </Tabs>
            <p className="mt-6 text-xs text-foreground-muted">{t.disclaimer}</p>
        </ErpLayout>
    );
}
