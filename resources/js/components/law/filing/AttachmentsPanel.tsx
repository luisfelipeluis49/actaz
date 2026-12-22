import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { formatBytes, mimeLabel, shortSha, filingText as t } from '../../../i18n/filingPackages';
import {
    Badge,
    Button,
    FormField,
    Input,
    Select,
    Table,
    TableBody,
    TableCell,
    TableEmpty,
    TableHead,
    TableHeaderCell,
    TableRow,
    useConfirm,
} from '../../ui';
import { SectionCard } from '../../deadlines/surface';
import type { AttachmentView, AvailableDocument, OptionItem } from './types';

const COLUMNS = [
    t.attachments.position,
    t.attachments.role,
    t.attachments.label,
    t.attachments.sha,
    t.attachments.size,
    t.attachments.mime,
];

function RemoveButton({ packageId, row, labelId }: { packageId: number; row: AttachmentView; labelId: string }) {
    const confirm = useConfirm();
    const remove = async () => {
        const question = {
            title: t.attachments.removeConfirm,
            description: t.attachments.removeConfirmDetail,
            confirmLabel: t.attachments.remove,
            tone: 'danger' as const,
        };
        if (!(await confirm(question))) return;
        router.delete(`/erp/juridico/peticionamento/${packageId}/anexos/${row.id}`, { preserveScroll: true });
    };
    return (
        <Button type="button" size="sm" variant="ghost" aria-describedby={labelId} onClick={remove}>
            {t.attachments.remove}
        </Button>
    );
}

function AttachmentRow({ packageId, row, editable }: { packageId: number; row: AttachmentView; editable: boolean }) {
    const labelId = `attachment-${row.id}-label`;
    return (
        <TableRow data-attachment-id={row.id}>
            <TableCell className="tabular-nums">{row.position}</TableCell>
            <TableCell>
                <Badge tone={row.role === 'petition' ? 'gold' : 'neutral'}>{row.role_label}</Badge>
            </TableCell>
            <TableCell id={labelId}>{row.label}</TableCell>
            <TableCell className="font-mono text-xs" title={row.document_sha256}>
                {shortSha(row.document_sha256)}
            </TableCell>
            <TableCell className="tabular-nums">{formatBytes(row.size_bytes)}</TableCell>
            <TableCell>{mimeLabel(row.mime_type)}</TableCell>
            {editable && (
                <TableCell>
                    <RemoveButton packageId={packageId} row={row} labelId={labelId} />
                </TableCell>
            )}
        </TableRow>
    );
}

function AttachmentsTable({
    packageId,
    rows,
    editable,
}: {
    packageId: number;
    rows: AttachmentView[];
    editable: boolean;
}) {
    const columns = editable ? [...COLUMNS, t.attachments.actions] : COLUMNS;
    return (
        <Table caption={t.attachments.caption} captionHidden>
            <TableHead>
                <TableRow>
                    {columns.map((label) => (
                        <TableHeaderCell key={label}>{label}</TableHeaderCell>
                    ))}
                </TableRow>
            </TableHead>
            <TableBody>
                {rows.length === 0 ? (
                    <TableEmpty colSpan={columns.length}>{t.attachments.empty}</TableEmpty>
                ) : (
                    rows.map((row) => (
                        <AttachmentRow key={row.id} packageId={packageId} row={row} editable={editable} />
                    ))
                )}
            </TableBody>
        </Table>
    );
}

type AttachProps = { packageId: number; documents: AvailableDocument[]; roles: OptionItem[] };

/** Request body of `AttachInput`: the document id is an integer, a blank label falls back to the document title. */
export function attachPayload(data: { vault_document_id: string; role: string; label: string }) {
    return {
        vault_document_id: Number(data.vault_document_id),
        role: data.role,
        label: data.label.trim() === '' ? null : data.label.trim(),
    };
}

function useAttachForm(packageId: number) {
    const form = useForm({ vault_document_id: '', role: '', label: '' });
    form.transform((data) => attachPayload(data) as unknown as typeof data);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (!form.data.vault_document_id) {
            form.setError('vault_document_id', 'Selecione o documento do Cofre.');
            return;
        }
        form.post(`/erp/juridico/peticionamento/${packageId}/anexos`, {
            preserveScroll: true,
            onSuccess: () => form.reset(),
        });
    };
    return { form, submit };
}

type AttachForm = ReturnType<typeof useAttachForm>['form'];

function documentOptions(documents: AvailableDocument[]) {
    return documents.map((d) => ({
        value: String(d.id),
        label: `${d.title} (${mimeLabel(d.mime_type)}, ${formatBytes(d.size_bytes)})`,
    }));
}

function AttachSelects({
    form,
    documents,
    roles,
}: {
    form: AttachForm;
    documents: AvailableDocument[];
    roles: OptionItem[];
}) {
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            <FormField
                id="attach-document"
                label={t.attachments.document}
                required
                error={form.errors.vault_document_id}
            >
                <Select
                    name="vault_document_id"
                    value={form.data.vault_document_id}
                    onChange={(e) => form.setData('vault_document_id', e.target.value)}
                    placeholder={t.attachments.chooseDocument}
                    options={documentOptions(documents)}
                />
            </FormField>
            <FormField id="attach-role" label={t.attachments.role} required error={form.errors.role}>
                <Select
                    name="role"
                    value={form.data.role}
                    onChange={(e) => form.setData('role', e.target.value)}
                    placeholder={t.attachments.chooseRole}
                    options={roles}
                />
            </FormField>
        </div>
    );
}

function AttachDocumentForm({ packageId, documents, roles }: AttachProps) {
    const { form, submit } = useAttachForm(packageId);
    if (documents.length === 0) return <p className="text-sm text-foreground-muted">{t.attachments.noDocuments}</p>;
    return (
        <form
            onSubmit={submit}
            noValidate
            aria-labelledby="filing-attach-title"
            className="space-y-4"
            data-filing="attach-form"
        >
            <h3 id="filing-attach-title" className="text-sm font-semibold text-foreground">
                {t.attachments.addTitle}
            </h3>
            <AttachSelects form={form} documents={documents} roles={roles} />
            <FormField id="attach-label" label={t.attachments.customLabel} error={form.errors.label}>
                <Input
                    name="label"
                    maxLength={200}
                    value={form.data.label}
                    onChange={(e) => form.setData('label', e.target.value)}
                />
            </FormField>
            <Button type="submit" disabled={form.processing}>
                {t.attachments.submit}
            </Button>
        </form>
    );
}

type PanelProps = AttachProps & { attachments: AttachmentView[]; editable: boolean; confirmed: boolean };

/** Ordered index of the Vault documents in the package, with the attach form while editable. */
export default function AttachmentsPanel({
    packageId,
    attachments,
    documents,
    roles,
    editable,
    confirmed,
}: PanelProps) {
    return (
        <SectionCard
            id="filing-attachments"
            title={t.attachments.title}
            description={t.attachments.description}
            className="space-y-5"
        >
            <AttachmentsTable packageId={packageId} rows={attachments} editable={editable} />
            {editable && confirmed && <p className="text-sm text-foreground-muted">{t.attachments.invalidates}</p>}
            {editable && <AttachDocumentForm packageId={packageId} documents={documents} roles={roles} />}
        </SectionCard>
    );
}
