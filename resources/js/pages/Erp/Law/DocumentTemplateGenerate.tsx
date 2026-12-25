import { Head, Link, router, usePage } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { linkClass } from '../../../components/deadlines/surface';
import { Notice } from '../../../components/law/tools/Notice';
import { xsrfToken } from '../../../components/law/tools/templates/shared';
import {
    Button,
    FormField,
    Input,
    RecordPicker,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
    useRecordLabel,
} from '../../../components/ui';
import { documentTemplatesPtBR as t } from '../../../i18n/document-templates';
import ErpLayout from '../../../layouts/ErpLayout';

interface PreviewField {
    name: string;
    label: string;
    value: string | null;
    status: string;
}

type Subject = { id: number; label: string };

interface Props {
    firm: { id: number; name: string };
    template_id: number;
    template_name: string;
    document_type: string;
    version_number: number;
    fields: PreviewField[];
    missing: string[];
    legal_case: Subject | null;
    contact: Subject | null;
    /** The case has a client of its own, so another client does not fit it. */
    case_has_client: boolean;
    request_id: string;
}

/** Everything but the firm and the day comes from the client or the case, the lawyer and the fees too. */
const aboutSubject = (field: string) => !field.startsWith('escritorio.') && !field.startsWith('data.');

/** What the person typed. Another case or client clears the values about them: they belong to the one before. */
function useTyped({ legal_case, contact }: Props) {
    const subject = `${legal_case?.id ?? ''}/${contact?.id ?? ''}`;
    const [typedFor, setTypedFor] = useState(subject);
    const [manual, setManual] = useState<Record<string, string>>({});
    if (typedFor !== subject) {
        setTypedFor(subject);
        setManual(Object.fromEntries(Object.entries(manual).filter(([name]) => !aboutSubject(name))));
    }
    return { manual, setManual };
}

function useGenerate(props: Props) {
    const { manual, setManual } = useTyped(props);
    const [busy, setBusy] = useState(false);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        setBusy(true);
        const missingSet = new Set(props.missing);
        const values = Object.fromEntries(
            Object.entries(manual).filter(([name, value]) => missingSet.has(name) && value.trim() !== ''),
        );
        router.post(
            `/erp/juridico/modelos/${props.template_id}/gerar`,
            {
                request_id: props.request_id,
                legal_case_id: props.legal_case?.id ?? null,
                contact_id: props.contact?.id ?? null,
                values_json: JSON.stringify(values),
            },
            { headers: { 'X-XSRF-TOKEN': xsrfToken() }, onFinish: () => setBusy(false) },
        );
    };
    return { manual, setManual, busy, submit };
}

function BackToTemplates() {
    return (
        <Link href="/erp/juridico/modelos" className={linkClass}>
            {t.generate.back}
        </Link>
    );
}

function Description({ props }: { props: Props }) {
    return (
        <>
            <p>
                {t.generate.description} Versão {props.version_number}.
            </p>
            <p className="mt-1 text-xs">{t.generate.sealedNote}</p>
        </>
    );
}

/** Asks the server for the values of another case or client. What the person typed stays, except about the case and the client. */
function useSubjects({ template_id, legal_case, contact, case_has_client }: Props) {
    const show = (chosen: { legal_case_id?: string; contact_id?: string }) => {
        const asked = Object.fromEntries(Object.entries(chosen).filter(([, id]) => id));
        router.get(`/erp/juridico/modelos/${template_id}/gerar`, asked, {
            preserveState: true,
            preserveScroll: true,
            replace: true,
        });
    };
    return {
        // The case brings its own client, so a client chosen before does not stand in its way.
        chooseCase: (id: string) => show(id === '' ? { contact_id: String(contact?.id ?? '') } : { legal_case_id: id }),
        // Another client than the one of the case: the case no longer fits.
        chooseContact: (id: string) =>
            show(
                legal_case && !case_has_client
                    ? { legal_case_id: String(legal_case.id), contact_id: id }
                    : { contact_id: id },
            ),
    };
}

function SubjectPickers({ props }: { props: Props }) {
    const { legal_case, contact } = props;
    const { chooseCase, chooseContact } = useSubjects(props);
    return (
        <fieldset className="grid gap-4 md:grid-cols-2">
            <legend className="sr-only">{t.generate.subjectLegend}</legend>
            <FormField label={useRecordLabel('case', t.generate.caseLabel)} hint={t.generate.caseHint}>
                <RecordPicker
                    kind="case"
                    name="legal_case_id"
                    value={String(legal_case?.id ?? '')}
                    initial={legal_case}
                    onChange={chooseCase}
                />
            </FormField>
            <FormField label={useRecordLabel('contact', t.generate.contactLabel)}>
                <RecordPicker
                    kind="contact"
                    name="contact_id"
                    value={String(contact?.id ?? '')}
                    initial={contact}
                    onChange={chooseContact}
                />
            </FormField>
        </fieldset>
    );
}

type FieldTableProps = {
    fields: PreviewField[];
    manual: Record<string, string>;
    onChange: (name: string, value: string) => void;
};

function FieldRow({ field, manual, onChange }: Omit<FieldTableProps, 'fields'> & { field: PreviewField }) {
    return (
        <TableRow>
            <TableCell className="py-2">{field.label}</TableCell>
            <TableCell className="py-2">
                {field.status === 'ausente' ? (
                    <Input
                        aria-label={field.label}
                        placeholder={t.generate.manualPlaceholder}
                        maxLength={2000}
                        value={manual[field.name] ?? ''}
                        onChange={(event) => onChange(field.name, event.target.value)}
                    />
                ) : (
                    <span className="whitespace-pre-wrap">{field.value ?? '—'}</span>
                )}
            </TableCell>
            <TableCell className="py-2">{t.generate.status[field.status] ?? field.status}</TableCell>
        </TableRow>
    );
}

function FieldTable({ fields, manual, onChange }: FieldTableProps) {
    return (
        <Table caption={t.generate.missingTitle} captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>{t.generate.missingTitle}</TableHeaderCell>
                    <TableHeaderCell>{t.generate.valueHeader}</TableHeaderCell>
                    <TableHeaderCell>{t.generate.statusHeader}</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {fields.map((field) => (
                    <FieldRow key={field.name} field={field} manual={manual} onChange={onChange} />
                ))}
            </TableBody>
        </Table>
    );
}

export default function DocumentTemplateGenerate(props: Props) {
    const { errors: pageErrors } = usePage<{ errors?: Record<string, string> }>().props;
    const { manual, setManual, busy, submit } = useGenerate(props);
    return (
        <ErpLayout
            firmName={props.firm.name}
            title={props.template_name}
            lead={<BackToTemplates />}
            description={<Description props={props} />}
        >
            <Head title={`${t.generate.title} — ActaZ`} />
            {pageErrors &&
                Object.values(pageErrors).map((message) => (
                    <Notice key={message} tone="danger" role="alert" className="mb-4">
                        {message}
                    </Notice>
                ))}
            <form onSubmit={submit} className="space-y-6">
                <SubjectPickers props={props} />
                <FieldTable
                    fields={props.fields}
                    manual={manual}
                    onChange={(name, value) => setManual({ ...manual, [name]: value })}
                />
                <Button type="submit" disabled={busy}>
                    {t.generate.submit}
                </Button>
            </form>
        </ErpLayout>
    );
}
