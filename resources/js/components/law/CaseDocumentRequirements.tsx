import { Link, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Lively } from '@/components/motion';
import { Button, Section } from '@/components/ui';

import { type AiOff, aiOffSentence, aiOffText } from '../../i18n/ai-off';
import { documentValidationPtBR as t } from '../../i18n/documentValidation';
import FormFromButton, { FormEnd } from './cases/FormFromButton';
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
    label_unreadable?: boolean;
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
    /** The case's client, whose documents are asked for most of the time. */
    clientId?: number;
    vaultDocuments: CaseVaultOption[];
}

type AddProps = Pick<Props, 'caseId' | 'expectedKinds' | 'contacts' | 'clientId'> & { onDone: () => void };

function AddRequirementForm({ caseId, expectedKinds, contacts, clientId, onDone }: AddProps) {
    const client = contacts.find(({ id }) => id === clientId);
    const form = useForm<RequirementData>({
        label: '',
        expected_kind: expectedKinds[0]?.value ?? 'rg_cnh',
        max_age_days: '',
        contact_id: client ? String(client.id) : '',
    });
    const add = (event: FormEvent) => {
        event.preventDefault();
        form.transform(requirementPayload);
        form.post(`/erp/juridico/processos/${caseId}/documentos-exigidos`, {
            preserveScroll: true,
            onSuccess: onDone,
        });
    };
    return (
        <form onSubmit={add} className="space-y-4">
            <RequirementFields
                idPrefix="doc-req"
                data={form.data}
                errors={form.errors}
                setField={(field, value) => form.setData(field, value)}
                expectedKinds={expectedKinds}
                contacts={contacts}
            />
            <FormEnd onCancel={onDone}>
                <Button type="submit" size="sm" loading={form.processing}>
                    {t.addButton}
                </Button>
            </FormEnd>
        </form>
    );
}

/** Why uploads are not checked automatically, with the page to fix it when this person may open it. */
function AiOffLine() {
    const off = usePage<{ ai_off?: AiOff | null }>().props.ai_off;
    return (
        <>
            {t.aiDisabledNotice} {aiOffSentence(off)}
            {off?.href && (
                <>
                    {' '}
                    <Link href={off.href} className="underline">
                        {aiOffText.link}
                    </Link>
                </>
            )}
        </>
    );
}

/** Documents required from the client on the dossier (#29), with AI pre-validation and a human decision. */
export default function CaseDocumentRequirements(props: Props) {
    const { caseId, canValidate, aiEnabled, requirements, contacts, expectedKinds, vaultDocuments } = props;
    const options = { expectedKinds, contacts, vaultDocuments };
    return (
        <Section title={t.sectionTitle} description={!aiEnabled && <AiOffLine />} id="case-document-requirements">
            {requirements.length > 0 && (
                <Lively className="-mt-3.5 mb-3 divide-y divide-border border-b border-border">
                    {requirements.map((req) => (
                        <RequirementCard
                            key={req.id}
                            caseId={caseId}
                            req={req}
                            canValidate={canValidate}
                            {...options}
                        />
                    ))}
                </Lively>
            )}
            {canValidate && contacts.length > 0 ? (
                <FormFromButton
                    button={t.addTitle}
                    form={(close) => (
                        <AddRequirementForm
                            caseId={caseId}
                            expectedKinds={expectedKinds}
                            contacts={contacts}
                            clientId={props.clientId}
                            onDone={close}
                        />
                    )}
                >
                    {requirements.length === 0 && t.empty}
                </FormFromButton>
            ) : (
                requirements.length === 0 && <p className="text-sm text-foreground-muted">{t.empty}</p>
            )}
        </Section>
    );
}
