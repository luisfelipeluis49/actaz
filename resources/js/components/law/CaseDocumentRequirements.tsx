import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Button, Card } from '@/components/ui';

import { documentValidationPtBR as t } from '../../i18n/documentValidation';
import RequirementCard from './cases/RequirementCard';
import RequirementFields, { type RequirementData, requirementPayload } from './cases/RequirementFields';

export interface ValidationResultView {
    id: number;
    vault_document_id: number;
    outcome: string;
    detected_kind: string;
    detected_kind_label: string;
    kind_matches: boolean | null;
    legibility: string;
    detected_issue_date: string | null;
    detected_expiry_date: string | null;
    age_days: number | null;
    within_max_age: boolean | null;
    holder_name_matches: string;
    completeness: string;
    confidence: string;
    issues: string[];
    summary: string | null;
    provider: string | null;
    model: string | null;
    request_id: string | null;
    created_at: string;
}

export interface DocumentRequirementView {
    id: number;
    label: string;
    expected_kind: string;
    expected_kind_label: string;
    max_age_days: number | null;
    status: string;
    manual_validation: boolean;
    contact_id: number;
    contact_name: string | null;
    vault_document_id: number | null;
    vault_document_title: string | null;
    reviewed_by_name: string | null;
    reviewed_at: string | null;
    review_notes: string | null;
    latest_result: ValidationResultView | null;
    history: ValidationResultView[];
}

export interface ExpectedKindOption {
    value: string;
    label: string;
}

export interface CaseContactOption {
    id: number;
    name: string;
}

export interface CaseVaultOption {
    id: number;
    title: string;
    mime_type: string;
}

interface Props {
    caseId: number;
    canValidate: boolean;
    aiEnabled: boolean;
    expectedKinds: ExpectedKindOption[];
    requirements: DocumentRequirementView[];
    contacts: CaseContactOption[];
    vaultDocuments: CaseVaultOption[];
}

function AddRequirementForm({ caseId, expectedKinds, contacts }: Pick<Props, 'caseId' | 'expectedKinds' | 'contacts'>) {
    const addForm = useForm<RequirementData>({
        label: '',
        expected_kind: expectedKinds[0]?.value ?? 'rg_cnh',
        max_age_days: '',
        contact_id: contacts[0] ? String(contacts[0].id) : '',
    });

    const handleAdd = (e: FormEvent) => {
        e.preventDefault();
        router.post(`/erp/juridico/processos/${caseId}/documentos-exigidos`, requirementPayload(addForm.data), {
            preserveScroll: true,
            onSuccess: () => addForm.setData('label', ''),
        });
    };

    return (
        <form onSubmit={handleAdd} className="space-y-3 border-t border-border pt-4">
            <h3 className="text-sm font-semibold text-foreground">{t.addTitle}</h3>
            <RequirementFields
                idPrefix="doc-req"
                data={addForm.data}
                setField={(field, value) => addForm.setData(field, value)}
                expectedKinds={expectedKinds}
                contacts={contacts}
                placeholders
            />
            <Button type="submit" disabled={addForm.processing}>
                {t.addButton}
            </Button>
        </form>
    );
}

/** Documents required from the client on the dossier (#29), with AI pre-validation and a human decision. */
export default function CaseDocumentRequirements(props: Props) {
    const { caseId, canValidate, aiEnabled, requirements, contacts } = props;
    return (
        <Card as="section" aria-labelledby="case-document-requirements" className="space-y-4 p-6">
            <h2 id="case-document-requirements" className="font-serif text-xl text-foreground">
                {t.sectionTitle}
            </h2>
            {!aiEnabled && (
                <p className="rounded-control border border-border bg-warning-subtle px-3 py-2 text-xs text-warning-emphasis">
                    {t.aiDisabledNotice}
                </p>
            )}
            {requirements.length === 0 ? (
                <p className="text-sm text-foreground-muted">{t.empty}</p>
            ) : (
                <ul className="space-y-3">
                    {requirements.map((req) => (
                        <RequirementCard key={req.id} {...props} req={req} />
                    ))}
                </ul>
            )}
            {canValidate && contacts.length > 0 && <AddRequirementForm {...props} caseId={caseId} />}
        </Card>
    );
}
