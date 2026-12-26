import { Head, router, usePage } from '@inertiajs/react';
import { useState } from 'react';

import CredentialReveal from '../../../../components/law/CredentialReveal';
import {
    type CredentialOptions,
    CredentialForm,
    type CredentialRow,
} from '../../../../components/law/tools/CredentialForm';
import { Notice } from '../../../../components/law/tools/Notice';
import { Lively, Reveal } from '../../../../components/motion';
import { Button, Section, useConfirm } from '../../../../components/ui';
import { formatTimestampBR } from '../../../../i18n/cases';
import { unreadableText } from '../../../../i18n/unreadable';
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
            {credential.is_unreadable && <p className="text-xs text-danger">{unreadableText.credential}</p>}
        </div>
    );
}

function RemoveButton({ credential }: { credential: CredentialRow }) {
    const confirm = useConfirm();
    const remove = async () => {
        const title = `Excluir a credencial de ${credential.portal_name}?`;
        if (!(await confirm({ title, confirmLabel: 'Excluir credencial', tone: 'danger' }))) return;
        router.delete(`/erp/juridico/cofre/${credential.id}`);
    };
    return (
        <Button size="sm" variant="secondary" onClick={remove}>
            Excluir
        </Button>
    );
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
                        <RemoveButton credential={credential} />
                    </div>
                )}
            </div>
            <CredentialReveal credentialId={credential.id} portalName={credential.portal_name} />
            {editing && (
                <Reveal>
                    <div className="mt-3 rounded-control border border-border p-4">
                        <CredentialForm credential={credential} options={options} onDone={onToggle} />
                    </div>
                </Reveal>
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
        <Section id="credentials-list" title="Credenciais">
            {credentials.length === 0 ? (
                <p className="text-sm text-foreground-muted">Nenhuma credencial cadastrada.</p>
            ) : (
                <Lively as="ul" className="divide-y divide-border">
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
                </Lively>
            )}
        </Section>
    );
}

const INTRO =
    'Logins e senhas de portais dos tribunais ficam criptografados. Para ver uma credencial, confirme sua senha; cada consulta fica registrada no histórico, sem o conteúdo. Credenciais de processos em segredo de justiça só aparecem para os membros autorizados.';

/** Jurídico > Cofre: court portal credentials, encrypted at rest and revealed on demand (#28). */
export default function CredentialsIndex({ firm, credentials, cases, members, can_manage }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const options = { cases, members };
    return (
        <ErpLayout firmName={firm.name} title="Cofre de credenciais" description={INTRO}>
            <Head title="Cofre de credenciais — ActaZ" />
            <div className="space-y-6">
                {typeof status === 'string' && (
                    <Notice tone="success" role="status">
                        {status}
                    </Notice>
                )}
                <CredentialList credentials={credentials} options={options} canManage={can_manage} />
                {can_manage && (
                    <Section id="credentials-new" title="Nova credencial">
                        <CredentialForm credential={null} options={options} />
                    </Section>
                )}
            </div>
        </ErpLayout>
    );
}
