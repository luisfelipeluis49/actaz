import { Head, Link, router, usePage } from '@inertiajs/react';

import { Notice } from '../../../components/law/tools/Notice';
import { Card, Select, buttonClasses } from '../../../components/ui';
import type { DocumentRow } from '../../../components/vault/types';
import { VaultDocumentItem, type VaultPermissions } from '../../../components/vault/VaultDocumentItem';
import { VaultUploadForm } from '../../../components/vault/VaultUploadForm';
import { vaultPtBR as t } from '../../../i18n/vault';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    documents: DocumentRow[];
    cases: { id: number; label: string }[];
    contacts: { id: number; name: string }[];
    kinds: string[];
    lifecycle_states: string[];
    selected_lifecycle_state: string | null;
    can_manage: boolean;
    can_manage_lifecycle: boolean;
    can_dispose: boolean;
}

function VaultNotices() {
    const { status, errors: pageErrors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    return (
        <>
            {typeof status === 'string' && (
                <Notice tone="success" role="status" className="mb-5">
                    {status}
                </Notice>
            )}
            {pageErrors && Object.values(pageErrors).length > 0 && (
                <Notice tone="danger" role="alert" className="mb-5">
                    {Object.values(pageErrors)[0]}
                </Notice>
            )}
        </>
    );
}

function filterByLifecycle(value: string) {
    router.get('/erp/juridico/documentos', value ? { lifecycle_state: value } : {}, {
        preserveState: true,
        replace: true,
    });
}

function LifecycleFilter({ states, selected }: { states: string[]; selected: string | null }) {
    return (
        <div className="flex items-center gap-2">
            <label htmlFor="vault-filter-lifecycle" className="text-sm text-foreground">
                {t.filterByLifecycle}
            </label>
            <Select
                id="vault-filter-lifecycle"
                value={selected ?? ''}
                onChange={(e) => filterByLifecycle(e.target.value)}
                placeholder={t.allStates}
                options={states.map((st) => ({ value: st, label: t.lifecycleLabels[st] ?? st }))}
                className="h-9"
            />
        </div>
    );
}

function DocumentList(props: {
    documents: DocumentRow[];
    states: string[];
    selected: string | null;
    perms: VaultPermissions;
}) {
    return (
        <Card as="section" aria-labelledby="vault-list-title" className="overflow-hidden">
            <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border px-5 py-4">
                <h2 id="vault-list-title" className="font-semibold text-foreground">
                    {t.storedDocuments}
                </h2>
                <LifecycleFilter states={props.states} selected={props.selected} />
            </div>
            {props.documents.length === 0 ? (
                <p className="px-5 py-8 text-sm text-foreground-muted">{t.empty}</p>
            ) : (
                <ul className="divide-y divide-border">
                    {props.documents.map((document) => (
                        <VaultDocumentItem key={document.id} document={document} perms={props.perms} />
                    ))}
                </ul>
            )}
        </Card>
    );
}

export default function Vault(props: Props) {
    const { firm, can_manage, can_dispose } = props;
    const perms = { canManage: can_manage, canManageLifecycle: props.can_manage_lifecycle };
    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />
            <VaultNotices />
            <div className="mb-6 flex flex-wrap items-center justify-between gap-4">
                <p className="max-w-3xl text-sm leading-6 text-foreground-muted">{t.pageDescription}</p>
                {can_dispose && (
                    <Link href="/adm/eliminacao-documentos" className={buttonClasses('secondary', 'md')}>
                        {t.disposalLink}
                    </Link>
                )}
            </div>
            {can_manage && (
                <VaultUploadForm options={{ kinds: props.kinds, cases: props.cases, contacts: props.contacts }} />
            )}
            <DocumentList
                documents={props.documents}
                states={props.lifecycle_states}
                selected={props.selected_lifecycle_state}
                perms={perms}
            />
        </ErpLayout>
    );
}
