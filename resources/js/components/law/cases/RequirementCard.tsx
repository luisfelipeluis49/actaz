import { router, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { Badge, type BadgeTone, Button } from '@/components/ui';

import { formatTimestampBR } from '../../../i18n/cases';
import { documentValidationPtBR as t } from '../../../i18n/documentValidation';
import type {
    CaseContactOption,
    CaseVaultOption,
    DocumentRequirementView,
    ExpectedKindOption,
} from '../CaseDocumentRequirements';
import { AttachForm, DecisionBar, UploadForm } from './RequirementActions';
import RequirementFields, { type RequirementData, requirementPayload } from './RequirementFields';
import { FindingHistory, LatestFinding } from './RequirementFinding';

const statusTones: Record<string, BadgeTone> = {
    pendente: 'neutral',
    recebido: 'info',
    em_validacao: 'info',
    validado: 'success',
    requer_atencao: 'warning',
    recusado: 'danger',
};

export interface RequirementCardProps {
    caseId: number;
    req: DocumentRequirementView;
    canValidate: boolean;
    expectedKinds: ExpectedKindOption[];
    contacts: CaseContactOption[];
    vaultDocuments: CaseVaultOption[];
}

function RequirementHeader({ req }: { req: DocumentRequirementView }) {
    return (
        <div className="flex flex-wrap items-start justify-between gap-2">
            <div>
                <p className="font-medium text-foreground">{req.label}</p>
                <p className="text-xs text-foreground-muted">
                    {req.expected_kind_label}
                    {req.max_age_days ? ` · ${t.maxAgeLabel(req.max_age_days)}` : ''}
                    {req.contact_name ? ` · ${t.holderFieldLabel}: ${req.contact_name}` : ''}
                </p>
                {req.vault_document_title && (
                    <p className="mt-1 text-xs text-foreground">
                        {t.linkedFileLabel}: <span className="font-medium">{req.vault_document_title}</span>
                    </p>
                )}
            </div>
            <div className="flex flex-wrap items-center gap-2">
                {req.manual_validation && <Badge>{t.manualBadge}</Badge>}
                <Badge tone={statusTones[req.status] ?? 'neutral'}>{t.statusLabels[req.status] ?? req.status}</Badge>
            </div>
        </div>
    );
}

interface EditProps extends Omit<RequirementCardProps, 'canValidate' | 'vaultDocuments'> {
    base: string;
    onDone: () => void;
}

function EditRequirementForm({ req, base, expectedKinds, contacts, onDone }: EditProps) {
    const editForm = useForm<RequirementData>({
        label: req.label,
        expected_kind: req.expected_kind,
        max_age_days: req.max_age_days ? String(req.max_age_days) : '',
        contact_id: String(req.contact_id),
    });

    const handleEdit = (e: FormEvent) => {
        e.preventDefault();
        router.put(base, requirementPayload(editForm.data), { preserveScroll: true, onSuccess: onDone });
    };

    return (
        <form onSubmit={handleEdit} className="space-y-3 border-t border-border pt-3">
            <RequirementFields
                idPrefix={`doc-req-${req.id}`}
                data={editForm.data}
                setField={(field, value) => editForm.setData(field, value)}
                expectedKinds={expectedKinds}
                contacts={contacts}
            />
            <div className="flex gap-2">
                <Button type="submit" size="sm">
                    {t.saveButton}
                </Button>
                <Button variant="secondary" size="sm" onClick={onDone}>
                    {t.cancelButton}
                </Button>
            </div>
        </form>
    );
}

function ManageRequirement({
    base,
    req,
    vaultDocuments,
    onToggleEdit,
}: {
    base: string;
    req: DocumentRequirementView;
    vaultDocuments: CaseVaultOption[];
    onToggleEdit: () => void;
}) {
    return (
        <div className="space-y-3 border-t border-border pt-3">
            <div className="grid gap-3 sm:grid-cols-2">
                <UploadForm base={base} />
                {vaultDocuments.length > 0 && <AttachForm base={base} vaultDocuments={vaultDocuments} />}
            </div>
            <DecisionBar base={base} req={req} onToggleEdit={onToggleEdit} />
        </div>
    );
}

/** One required document on the dossier (#29): status, AI finding, history and the reviewer's actions. */
export default function RequirementCard(props: RequirementCardProps) {
    const { caseId, req, canValidate, vaultDocuments } = props;
    const [editing, setEditing] = useState(false);
    const base = `/erp/juridico/processos/${caseId}/documentos-exigidos/${req.id}`;

    return (
        <li className="space-y-3 rounded-card border border-border bg-surface p-4">
            <RequirementHeader req={req} />
            {req.reviewed_by_name && req.reviewed_at && (
                <p className="text-xs text-foreground-muted">
                    {t.reviewedBy(req.reviewed_by_name)} em {formatTimestampBR(req.reviewed_at)}
                    {req.review_notes ? ` — "${req.review_notes}"` : ''}
                </p>
            )}
            {req.latest_result && <LatestFinding result={req.latest_result} />}
            {req.history.length > 0 && <FindingHistory history={req.history} />}
            {canValidate && editing && <EditRequirementForm {...props} base={base} onDone={() => setEditing(false)} />}
            {canValidate && (
                <ManageRequirement
                    base={base}
                    req={req}
                    vaultDocuments={vaultDocuments}
                    onToggleEdit={() => setEditing((v) => !v)}
                />
            )}
        </li>
    );
}
