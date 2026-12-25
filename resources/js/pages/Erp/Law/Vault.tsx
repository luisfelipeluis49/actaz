import { Head, Link, usePage } from '@inertiajs/react';

import { Lively } from '../../../components/motion';
import {
    Button,
    buttonClasses,
    EmptyState,
    FilterBar,
    FilterGroup,
    type Filters,
    FilterSelect,
    Notice,
    Section,
    useFilters,
} from '../../../components/ui';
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
    selected_document: number | null;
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

/** The page as the search opens it: one document, and the way to the whole list. */
function OneDocument() {
    return (
        <Notice tone="info" className="mb-4">
            {t.oneDocument}{' '}
            <Link href="/erp/juridico/documentos" className="ax-focus-ring rounded-control font-medium underline">
                {t.allDocuments}
            </Link>
        </Notice>
    );
}

function LifecycleFilter({ filters, states }: { filters: Filters; states: string[] }) {
    const options = states.map((state) => ({ value: state, label: t.lifecycleLabels[state] ?? state }));
    return (
        <FilterBar label={t.filterByLifecycle} filters={filters} className="mb-4">
            <FilterGroup>
                <FilterSelect
                    name="lifecycle_state"
                    label={t.filterByLifecycle}
                    empty={t.allStates}
                    options={options}
                />
            </FilterGroup>
        </FilterBar>
    );
}

function NoDocuments({ filters }: { filters: Filters }) {
    const clear = (
        <Button variant="secondary" onClick={filters.clear}>
            Limpar filtros
        </Button>
    );
    return (
        <EmptyState title={t.empty} action={filters.active && clear}>
            {!filters.active && t.emptyHint}
        </EmptyState>
    );
}

function DocumentList(props: { documents: DocumentRow[]; filters: Filters; perms: VaultPermissions }) {
    if (props.documents.length === 0) return <NoDocuments filters={props.filters} />;
    return (
        <Section title={t.storedDocuments}>
            <Lively as="ul" className="-mx-5 -mb-5 divide-y divide-border border-t border-border">
                {props.documents.map((document) => (
                    <VaultDocumentItem key={document.id} document={document} perms={props.perms} />
                ))}
            </Lively>
        </Section>
    );
}

export default function Vault(props: Props) {
    const { firm, can_manage, can_dispose } = props;
    const perms = { canManage: can_manage, canManageLifecycle: props.can_manage_lifecycle };
    const filters = useFilters('/erp/juridico/documentos', { lifecycle_state: props.selected_lifecycle_state });
    const disposal = (
        <Link href="/adm/eliminacao-documentos" className={buttonClasses('secondary', 'md')}>
            {t.disposalLink}
        </Link>
    );
    return (
        <ErpLayout
            firmName={firm.name}
            title={t.pageTitle}
            description={t.pageDescription}
            actions={can_dispose && disposal}
        >
            <Head title={`${t.pageTitle} — ActaZ`} />
            <VaultNotices />
            {can_manage && (
                <VaultUploadForm options={{ kinds: props.kinds, cases: props.cases, contacts: props.contacts }} />
            )}
            {props.selected_document ? <OneDocument /> : null}
            <LifecycleFilter filters={filters} states={props.lifecycle_states} />
            <DocumentList documents={props.documents} filters={filters} perms={perms} />
        </ErpLayout>
    );
}
