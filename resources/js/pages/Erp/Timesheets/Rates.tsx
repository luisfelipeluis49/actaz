import { Head } from '@inertiajs/react';
import { useState } from 'react';

import { CaseBillingList } from '../../../components/timesheets/CaseBillingList';
import { HoursNav } from '../../../components/timesheets/HoursNav';
import { RateDialogs, type RateTask } from '../../../components/timesheets/RateDialogs';
import { type RatesPage, withoutRate } from '../../../components/timesheets/rates';
import { BandsTable, MembersTable } from '../../../components/timesheets/RateTables';
import { Button, Tab, TabList, TabPanel, Tabs } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';

/** "4 pessoas, 1 ainda sem tarifa". */
function ratesSummary({ members }: RatesPage): string {
    const people = members.length === 1 ? '1 pessoa' : `${members.length} pessoas`;
    const missing = members.filter(withoutRate).length;
    return missing === 0 ? `${people}, todas com tarifa` : `${people}, ${missing} ainda sem tarifa`;
}

type RatesTab = 'people' | 'bands' | 'cases';

type RatesTabsProps = {
    page: RatesPage;
    tab: RatesTab;
    onTab: (tab: RatesTab) => void;
    onTask: (task: RateTask) => void;
};

function RatesTabs({ page, tab, onTab, onTask }: RatesTabsProps) {
    const { bands, members, cases } = page;
    return (
        <Tabs value={tab} onValueChange={(value) => onTab(value as RatesTab)}>
            <TabList label="Tarifas da equipe e dos processos">
                <Tab value="people">Pessoas</Tab>
                <Tab value="bands">Faixas</Tab>
                <Tab value="cases">Cobrança por processo</Tab>
            </TabList>
            <TabPanel value="people">
                <MembersTable members={members} bands={bands} onChange={(member) => onTask({ member })} />
            </TabPanel>
            <TabPanel value="bands">
                <BandsTable bands={bands} members={members} onRename={(band) => onTask({ band })} />
            </TabPanel>
            <TabPanel value="cases">
                <CaseBillingList cases={cases} />
            </TabPanel>
        </Tabs>
    );
}

export default function TimesheetsRates(page: RatesPage) {
    const [tab, setTab] = useState<RatesTab>('people');
    const [task, setTask] = useState<RateTask | null>(null);
    const close = () => setTask(null);
    /* The new band is the last row of its own tab, which comes to the front. */
    const onBand = () => {
        close();
        setTab('bands');
    };
    return (
        <ErpLayout
            firmName={page.firm.name}
            title="Tarifas"
            description={ratesSummary(page)}
            actions={<Button onClick={() => setTask('band')}>Nova faixa</Button>}
        >
            <Head title="Tarifas · ActaZ" />
            <div className="space-y-6">
                <HoursNav current="rates" cases={page.cases} />
                <RatesTabs page={page} tab={tab} onTab={setTab} onTask={setTask} />
            </div>
            <RateDialogs task={task} bands={page.bands} onClose={close} onBand={onBand} />
        </ErpLayout>
    );
}
