import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { crmButton } from '../../../components/crm/Fields';
import IntakePracticeArea from '../../../components/crm/IntakePracticeArea';
import { BasicFields, LegalTriageFields, triageInitial } from '../../../components/crm/TriageFields';
import { crm } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

export default function Triage({ firm, legal_triage }: { firm: { name: string }; legal_triage: boolean }) {
    const form = useForm(triageInitial);
    const title = legal_triage ? crm.triage : crm.newLead;

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.post('/erp/crm/contacts');
    }

    return (
        <ErpLayout firmName={firm.name} title={title}>
            <Head title={title} />
            <Link
                href="/erp/crm/contacts"
                className="ax-focus-ring mb-4 inline-block rounded-sm text-sm text-foreground underline underline-offset-2"
            >
                {crm.back}
            </Link>
            <form
                onSubmit={submit}
                className="max-w-3xl space-y-4 rounded-card border border-border bg-surface p-5 text-foreground shadow-elev-1"
            >
                <BasicFields form={form} />
                <IntakePracticeArea
                    value={form.data.practice_area}
                    onChange={(value) => form.setData('practice_area', value)}
                    error={form.errors.practice_area}
                />
                {legal_triage && <LegalTriageFields form={form} />}
                <button type="submit" disabled={form.processing} className={crmButton}>
                    {form.processing ? crm.saving : crm.save}
                </button>
            </form>
        </ErpLayout>
    );
}
