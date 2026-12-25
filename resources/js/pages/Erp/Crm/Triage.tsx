import { Head, Link, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, useRef } from 'react';

import { type Decision, type KnownContact, KnownContacts } from '../../../components/crm/KnownContacts';
import { ConsentFields, PersonFields, RequestFields, triageInitial } from '../../../components/crm/TriageFields';
import { Button, buttonClasses, cn } from '../../../components/ui';
import { crm, triageText as text } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

/** The form of a new lead. The server may refuse it with a question: does the firm know this person already? */
function useTriage() {
    const form = useForm(triageInitial);
    const fields = useRef<HTMLFormElement>(null);
    const known = usePage().flash.known_contacts;
    const question = (form.errors as Record<string, string | undefined>).known_contact;
    const showFirst = () =>
        requestAnimationFrame(() =>
            fields.current?.querySelector<HTMLElement>('[aria-invalid="true"], [data-question]')?.focus(),
        );
    function save(decision: Decision = {}) {
        form.transform((data) => ({ ...data, ...decision }));
        form.post('/erp/crm/contacts', { preserveScroll: 'errors', onError: showFirst });
    }
    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        save();
    }
    return { form, fields, question, known: Array.isArray(known) ? (known as KnownContact[]) : null, save, submit };
}

export default function Triage({ firm, legal_triage }: { firm: { name: string }; legal_triage: boolean }) {
    const { form, fields, question, known, save, submit } = useTriage();
    const title = legal_triage ? crm.triage : crm.newLead;
    return (
        <ErpLayout firmName={firm.name} title={title} description={<p>{text.what}</p>}>
            <Head title={title} />
            <form ref={fields} onSubmit={submit} className={cn(!legal_triage && 'max-w-3xl')}>
                <div className={cn('grid items-start gap-6', legal_triage && 'lg:grid-cols-[3fr_2fr]')}>
                    <div className="min-w-0 space-y-6">
                        <PersonFields form={form} />
                        <RequestFields form={form} legal={legal_triage} />
                    </div>
                    {legal_triage && <ConsentFields form={form} />}
                </div>
                {question && (
                    <KnownContacts question={question} contacts={known} busy={form.processing} onDecide={save} />
                )}
                <div className="mt-6 flex justify-end gap-2">
                    <Link href="/erp/crm/contacts" className={buttonClasses('secondary')}>
                        {text.cancel}
                    </Link>
                    <Button type="submit" loading={form.processing}>
                        {crm.save}
                    </Button>
                </div>
            </form>
        </ErpLayout>
    );
}
