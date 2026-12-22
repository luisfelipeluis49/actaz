import { router } from '@inertiajs/react';

import { Button, Menu, useConfirm } from '@/components/ui';

import { documentValidationPtBR as t } from '../../../i18n/documentValidation';
import type { DocumentRequirementView } from '../CaseDocumentRequirements';
import type { RequirementTask } from './RequirementDialogs';

/** What usually comes next: get the file, check it, or get another one. */
function nextStep({ vault_document_id, status }: DocumentRequirementView): [RequirementTask, string] | null {
    if (status === 'validado') return null;
    if (!vault_document_id) return ['file', 'Enviar arquivo'];
    return status === 'recusado' ? ['file', 'Enviar outro'] : ['decision', 'Conferir'];
}

interface Props {
    base: string;
    req: DocumentRequirementView;
    onTask: (task: RequirementTask) => void;
}

/** The usual next step of a requirement, and everything else behind "…". */
export default function RequirementActions({ base, req, onTask }: Props) {
    const confirm = useConfirm();
    const next = nextStep(req);
    const remove = async () => {
        const sure = await confirm({ title: t.removeConfirm(req.label), confirmLabel: 'Remover', tone: 'danger' });
        if (sure) router.delete(base, { preserveScroll: true });
    };
    return (
        <>
            {next && (
                <Button variant="secondary" size="sm" onClick={() => onTask(next[0])}>
                    {next[1]}
                </Button>
            )}
            <Menu
                label={`Ações de ${req.label}`}
                items={[
                    next?.[0] !== 'file' && { label: 'Enviar outro arquivo', onSelect: () => onTask('file') },
                    next?.[0] !== 'decision' && { label: 'Registrar decisão', onSelect: () => onTask('decision') },
                    Boolean(req.vault_document_id) && {
                        label: 'Validar de novo',
                        onSelect: () => router.post(`${base}/validar`, {}, { preserveScroll: true }),
                    },
                    { label: t.editButton, onSelect: () => onTask('edit') },
                    { label: t.removeButton, tone: 'danger', separated: true, onSelect: () => void remove() },
                ]}
            />
        </>
    );
}
