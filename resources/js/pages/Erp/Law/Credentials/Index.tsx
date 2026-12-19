import { Head, router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import CredentialReveal from '../../../../components/law/CredentialReveal';
import {
    type CredentialOptions,
    CredentialForm,
    type CredentialRow,
} from '../../../../components/law/tools/CredentialForm';
import { Notice } from '../../../../components/law/tools/Notice';
import { Button, Card } from '../../../../components/ui';
import { formatTimestampBR } from '../../../../i18n/cases';
import ErpLayout from '../../../../layouts/ErpLayout';

interface Props extends CredentialOptions {
    firm: { id: number; name: string };
    credentials: CredentialRow[];
    can_manage: boolean;
}

function CredentialSummary({ credential }: { credential: CredentialRow }) {
    return (
        <div>
            <p className="font-medium text-foreground">
                {credential.portal_name}
                {credential.court_ref && (
                    <span className="ml-1 text-xs text-foreground-muted">({credential.court_ref})</span>
                )}
            </p>
            <p className="text-xs text-foreground-muted">
                {credential.case_title ?? 'Credencial geral do escritório'}
                {' · '}
                Atualizada em {formatTimestampBR(credential.updated_at)}
                {credential.created_by_name ? ` · por ${credential.created_by_name}` : ''}
                {credential.holder_name ? ` · titular: ${credential.holder_name}` : ''}
            </p>
        </div>
    );
}

function remove(credential: CredentialRow) {
    if (window.confirm(`Excluir a credencial de ${credential.portal_name}?`)) {
        router.delete(`/erp/juridico/cofre/${credential.id}`);
    }
}

type ItemProps = {
    credential: CredentialRow;
    options: CredentialOptions;
    canManage: boolean;
    editing: boolean;
    onToggle: () => void;
};

function CredentialItem({ credential, options, canManage, editing, onToggle }: ItemProps) {
    return (
        <li className="py-3 text-sm">
            <div className="flex flex-wrap items-start justify-between gap-2">
                <CredentialSummary credential={credential} />
                {canManage && (
                    <div className="flex gap-2">
                        <Button size="sm" variant="secondary" onClick={onToggle} aria-expanded={editing}>
                            Editar
                        </Button>
                        <Button size="sm" variant="secondary" onClick={() => remove(credential)}>
                            Excluir
                        </Button>
                    </div>
                )}
            </div>
            <CredentialReveal credentialId={credential.id} portalName={credential.portal_name} />
            {editing && (
                <div className="mt-3 rounded-control border border-border p-4">
                    <CredentialForm credential={credential} options={options} onDone={onToggle} />
                </div>
            )}
        </li>
    );
}

function CredentialList({
    credentials,
    options,
    canManage,
}: {
    credentials: CredentialRow[];
    options: CredentialOptions;
    canManage: boolean;
}) {
    const [editing, setEditing] = useState<number | null>(null);
    return (
        <Card as="section" aria-labelledby="credentials-list" className="mb-6 p-6">
            <h2 id="credentials-list" className="mb-4 text-base font-semibold text-foreground">
                Credenciais
            </h2>
            {credentials.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhuma credencial cadastrada.</p>
            ) : (
                <ul className="divide-y divide-border">
                    {credentials.map((credential) => (
                        <CredentialItem
                            key={credential.id}
                            credential={credential}
                            options={options}
                            canManage={canManage}
                            editing={editing === credential.id}
                            onToggle={() => setEditing(editing === credential.id ? null : credential.id)}
                        />
                    ))}
                </ul>
            )}
        </Card>
    );
}

/** Jurídico > Cofre: court portal credentials, encrypted at rest and revealed on demand (#28). */
export default function CredentialsIndex({ firm, credentials, cases, members, can_manage }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const options = { cases, members };
    return (
        <ErpLayout firmName={firm.name} title="Cofre de credenciais">
            <Head title="Cofre de credenciais — ActaZ" />
            {typeof status === 'string' && (
                <Notice tone="success" role="status" className="mb-4">
                    {status}
                </Notice>
            )}
            <p className="mb-6 max-w-3xl text-sm text-foreground-muted">
                Logins e senhas de portais dos tribunais ficam criptografados. Para ver uma credencial, confirme sua
                senha; cada consulta fica registrada no histórico, sem o conteúdo. Credenciais de processos em segredo
                de justiça só aparecem para os membros autorizados.
            </p>
            <CredentialList credentials={credentials} options={options} canManage={can_manage} />
            {can_manage && (
                <Card as="section" aria-labelledby="credentials-new" className="p-6">
                    <h2 id="credentials-new" className="mb-4 text-base font-semibold text-foreground">
                        Nova credencial
                    </h2>
                    <CredentialForm credential={null} options={options} />
                </Card>
            )}
        </ErpLayout>
    );
}
