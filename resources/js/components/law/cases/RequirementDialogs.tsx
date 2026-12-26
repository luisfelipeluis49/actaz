import { useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { Button, Dialog, FormField, Input, Segmented, Select, Textarea } from '@/components/ui';

import { documentValidationPtBR as t } from '../../../i18n/documentValidation';
import { useUploadCheck } from '../../../lib/useUploadCheck';
import type {
    CaseContactOption,
    CaseVaultOption,
    DocumentRequirementView,
    ExpectedKindOption,
} from '../CaseDocumentRequirements';
import FileField from './FileField';
import { FormEnd } from './FormFromButton';
import RequirementFields, { type RequirementData, requirementPayload } from './RequirementFields';
import { LatestFinding } from './RequirementFinding';

function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

interface FileProps {
    /** Address of the requirement. */
    base: string;
    onDone: () => void;
}

/** Uploads a new file into the vault and links it to the requirement. */
function UploadForm({ base, onDone }: FileProps) {
    const form = useForm({ title: '', file: null as File | null });
    const check = useUploadCheck('document');
    const send = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${base}/upload`, {
            forceFormData: true,
            preserveScroll: true,
            headers: { 'X-XSRF-TOKEN': xsrfToken() },
            onHttpException: check.onHttpException,
            onSuccess: onDone,
        });
    };
    return (
        <form onSubmit={send} className="space-y-4">
            <FileField
                label="Arquivo"
                hint="PDF, JPG ou PNG, até 10 MB."
                accept=".pdf,.jpg,.jpeg,.png"
                error={check.problem ?? form.errors.file}
                take={check.take}
                onFile={(file) => form.setData('file', file)}
            />
            <FormField label="Título no cofre" hint="Em branco, vale o nome da exigência." error={form.errors.title}>
                <Input value={form.data.title} onChange={(e) => form.setData('title', e.target.value)} />
            </FormField>
            <FormEnd onCancel={onDone}>
                <Button type="submit" size="sm" disabled={!form.data.file} loading={form.processing}>
                    {t.uploadButton}
                </Button>
            </FormEnd>
        </form>
    );
}

/** Links a document already in the case's vault. */
function AttachForm({ base, onDone, documents }: FileProps & { documents: CaseVaultOption[] }) {
    const form = useForm({ vault_document_id: '' });
    const attach = (event: FormEvent) => {
        event.preventDefault();
        if (!form.data.vault_document_id) return;
        form.transform((data) => ({ vault_document_id: Number(data.vault_document_id) }));
        form.post(`${base}/vincular`, { preserveScroll: true, onSuccess: onDone });
    };
    return (
        <form onSubmit={attach} className="space-y-4">
            <FormField label="Documento do cofre" error={form.errors.vault_document_id}>
                <Select
                    value={form.data.vault_document_id}
                    onChange={(e) => form.setData('vault_document_id', e.target.value)}
                    placeholder={t.attachPlaceholder}
                    options={documents.map((doc) => ({ value: String(doc.id), label: doc.title }))}
                />
            </FormField>
            <FormEnd onCancel={onDone}>
                <Button type="submit" size="sm" disabled={!form.data.vault_document_id} loading={form.processing}>
                    {t.attachButton}
                </Button>
            </FormEnd>
        </form>
    );
}

/** The file of a requirement: a new one, or one the vault already has. */
export function FileForms({ base, onDone, documents }: FileProps & { documents: CaseVaultOption[] }) {
    const [source, setSource] = useState<'new' | 'vault'>('new');
    if (documents.length === 0) return <UploadForm base={base} onDone={onDone} />;
    return (
        <div className="space-y-4">
            <Segmented
                label="De onde vem o arquivo"
                value={source}
                onChange={setSource}
                options={[
                    { value: 'new', label: 'Arquivo novo' },
                    { value: 'vault', label: 'Já está no cofre' },
                ]}
            />
            {source === 'new' ? (
                <UploadForm base={base} onDone={onDone} />
            ) : (
                <AttachForm base={base} onDone={onDone} documents={documents} />
            )}
        </div>
    );
}

/** Human decision on the document: confirm or refuse, with a note for the team. */
export function DecisionForm({ base, onDone, req }: FileProps & { req: DocumentRequirementView }) {
    const form = useForm({ notes: '' });
    const errors = form.errors as { notes?: string; status?: string };
    const decide = (status: 'validado' | 'recusado') => {
        form.transform(({ notes }) => ({ status, notes: notes.trim() || null }));
        form.post(`${base}/decisao`, { preserveScroll: true, onSuccess: onDone });
    };
    return (
        <div className="space-y-4">
            {req.latest_result && <LatestFinding result={req.latest_result} />}
            <FormField label={t.notesPlaceholder} error={errors.notes ?? errors.status}>
                <Textarea rows={2} value={form.data.notes} onChange={(e) => form.setData('notes', e.target.value)} />
            </FormField>
            <FormEnd onCancel={onDone}>
                <Button variant="danger" size="sm" disabled={form.processing} onClick={() => decide('recusado')}>
                    {t.refuseButton}
                </Button>
                <Button size="sm" disabled={form.processing} onClick={() => decide('validado')}>
                    {t.confirmButton}
                </Button>
            </FormEnd>
        </div>
    );
}

interface EditProps extends FileProps {
    req: DocumentRequirementView;
    expectedKinds: ExpectedKindOption[];
    contacts: CaseContactOption[];
}

export function EditForm({ base, onDone, req, expectedKinds, contacts }: EditProps) {
    const form = useForm<RequirementData>({
        label: req.label_unreadable ? '' : req.label,
        expected_kind: req.expected_kind,
        max_age_days: req.max_age_days ? String(req.max_age_days) : '',
        contact_id: String(req.contact_id),
    });
    const save = (event: FormEvent) => {
        event.preventDefault();
        form.transform(requirementPayload);
        form.put(base, { preserveScroll: true, onSuccess: onDone });
    };
    return (
        <form onSubmit={save} className="space-y-4">
            <RequirementFields
                idPrefix={`doc-req-${req.id}`}
                data={form.data}
                errors={form.errors}
                setField={(field, value) => form.setData(field, value)}
                expectedKinds={expectedKinds}
                contacts={contacts}
                labelLost={req.label_unreadable}
            />
            <FormEnd onCancel={onDone}>
                <Button type="submit" size="sm" loading={form.processing}>
                    {t.saveButton}
                </Button>
            </FormEnd>
        </form>
    );
}

export type RequirementTask = 'file' | 'decision' | 'edit';

const TITLES: Record<RequirementTask, string> = {
    file: 'Arquivo do documento',
    decision: 'Conferir documento',
    edit: t.editTitle,
};

/** The one task open on a requirement. It grows out of the control that asked for it. */
export function RequirementDialog({
    task,
    vaultDocuments,
    ...props
}: EditProps & { task: RequirementTask | null; vaultDocuments: CaseVaultOption[] }) {
    const { base, req, onDone } = props;
    return (
        <Dialog
            open={task !== null}
            onClose={onDone}
            title={task && TITLES[task]}
            description={req.label}
            closeOnBackdrop={false}
        >
            {task === 'file' && <FileForms base={base} onDone={onDone} documents={vaultDocuments} />}
            {task === 'decision' && <DecisionForm base={base} onDone={onDone} req={req} />}
            {task === 'edit' && <EditForm {...props} />}
        </Dialog>
    );
}
