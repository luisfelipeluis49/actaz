import { Head, Link, useForm } from '@inertiajs/react';
import { type FormEvent, useRef } from 'react';

import { ConsentFields, PersonFields, RequestFields, triageInitial } from '../../../components/crm/TriageFields';
import { Button, buttonClasses, cn } from '../../../components/ui';
import { crm, triageText as text } from '../../../i18n/crm';
import ErpLayout from '../../../layouts/ErpLayout';

export default function Triage({ firm, legal_triage }: { firm: { name: string }; legal_triage: boolean }) {
    const form = useForm(triageInitial);
    const fields = useRef<HTMLFormElement>(null);
    const title = legal_triage ? crm.triage : crm.newLead;

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        const showFirst = () =>
            requestAnimationFrame(() => fields.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
        form.post('/erp/crm/contacts', { preserveScroll: 'errors', onError: showFirst });
    }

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
