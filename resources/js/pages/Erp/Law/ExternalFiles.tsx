import { Head, router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import { ExternalBrowser } from '../../../components/law/tools/external/ExternalBrowser';
import { ExternalImportForm } from '../../../components/law/tools/external/ExternalImportForm';
import type { ExternalDrive, ExternalItem, ImportOptions } from '../../../components/law/tools/external/types';
import { Notice } from '../../../components/law/tools/Notice';
import { Button, Card } from '../../../components/ui';
import { connectorsPtBR as t } from '../../../i18n/connectors';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props extends ImportOptions {
    firm: { id: number; name: string };
    configured: boolean;
    connection_status: 'disconnected' | 'connected' | 'reconnect_required';
    account_label: string | null;
    drives: ExternalDrive[];
    items: ExternalItem[];
    selected_drive_id: string | null;
    selected_folder_id: string | null;
    search_query: string | null;
    browse_error: string | null;
    can_import: boolean;
}

function NotConfigured() {
    return (
        <section className="max-w-2xl rounded-card border border-warning/40 bg-warning-subtle p-6 text-warning-emphasis">
            <h2 className="text-base font-semibold">{t.notConfiguredTitle}</h2>
            <p className="mt-2 text-sm">{t.notConfiguredDescription}</p>
        </section>
    );
}

function ConnectPrompt({ reconnect }: { reconnect: boolean }) {
    return (
        <Card as="section" className="max-w-2xl p-6">
            <h2 className="text-base font-semibold text-foreground">
                {reconnect ? t.reconnectTitle : t.disconnectedTitle}
            </h2>
            <p className="mt-2 text-sm text-foreground">
                {reconnect ? t.reconnectDescription : t.disconnectedDescription}
            </p>
            <Button className="mt-4" onClick={() => router.post('/erp/juridico/arquivos-externos/conectar')}>
                {reconnect ? t.reconnectAction : t.connectAction}
            </Button>
        </Card>
    );
}

function ConnectedBar({ accountLabel }: { accountLabel: string | null }) {
    return (
        <Card as="section" className="flex flex-wrap items-center justify-between gap-4 px-5 py-4">
            <div className="text-sm text-foreground">
                <span className="font-medium">{accountLabel ? t.connectedAs(accountLabel) : t.connectedGeneric}</span>
            </div>
            <Button
                size="sm"
                variant="secondary"
                onClick={() => router.post('/erp/juridico/arquivos-externos/desconectar')}
            >
                {t.disconnectAction}
            </Button>
        </Card>
    );
}

function ConnectedView(props: Props) {
    const [selectedItem, setSelectedItem] = useState<ExternalItem | null>(null);
    const options = { cases: props.cases, contacts: props.contacts, kinds: props.kinds };
    return (
        <div className="space-y-6">
            <ConnectedBar accountLabel={props.account_label} />
            <ExternalBrowser
                drives={props.drives}
                selectedDriveId={props.selected_drive_id}
                searchQuery={props.search_query}
                items={props.items}
                browseError={props.browse_error}
                canImport={props.can_import}
                onImport={setSelectedItem}
            />
            {selectedItem && props.can_import && (
                <ExternalImportForm
                    key={`${selectedItem.drive_id}:${selectedItem.item_id}`}
                    item={selectedItem}
                    options={options}
                    onClose={() => setSelectedItem(null)}
                />
            )}
        </div>
    );
}

function Content(props: Props) {
    if (!props.configured) {
        return <NotConfigured />;
    }
    if (props.connection_status !== 'connected') {
        return <ConnectPrompt reconnect={props.connection_status === 'reconnect_required'} />;
    }
    return <ConnectedView {...props} />;
}

export default function ExternalFiles(props: Props) {
    const { status } = usePage<{ status?: string }>().props;
    return (
        <ErpLayout firmName={props.firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            {typeof status === 'string' && (
                <Notice tone="success" role="status" className="mb-5">
                    {status}
                </Notice>
            )}
            <div className="mb-6">
                <p className="max-w-3xl text-sm leading-6 text-foreground-muted">{t.pageDescription}</p>
            </div>
            <Content {...props} />
        </ErpLayout>
    );
}
