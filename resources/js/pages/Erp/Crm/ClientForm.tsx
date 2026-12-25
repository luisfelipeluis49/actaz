import { Head, Link, useForm } from '@inertiajs/react';
import { type FormEvent, useEffect, useRef } from 'react';

import { AddressFields, IdentityFields, ReachFields } from '../../../components/crm/client/ClientFields';
import { clientValues, type StoredClient } from '../../../components/crm/client/client-form';
import FlashStatus from '../../../components/law/cases/FlashStatus';
import { Button, buttonClasses, Notice } from '../../../components/ui';
import { clientFormText as text } from '../../../i18n/crm-client';
import ErpLayout from '../../../layouts/ErpLayout';

type Props = { firm: { name: string }; client: StoredClient | null };

/** Whole forms are typed in a row here, so the cursor starts in the name and goes to the first field that is wrong. */
function useClientForm(client: StoredClient | null) {
    const form = useForm(clientValues(client));
    const fields = useRef<HTMLFormElement>(null);
    const focus = (selector: string) => fields.current?.querySelector<HTMLElement>(selector)?.focus();
    useEffect(() => focus('[name="name"]'), []);
    function save(another: boolean) {
        const options = {
            preserveScroll: 'errors' as const,
            // "Salvar e cadastrar outro" comes back to this page: only a refused form keeps what was typed.
            preserveState: 'errors' as const,
            onError: () => requestAnimationFrame(() => focus('[aria-invalid="true"], [role="alert"] input')),
        };
        form.transform((data) => ({ ...data, another }));
        if (client) form.put(`/erp/crm/contacts/${client.id}`, options);
        else form.post('/erp/crm/clientes', options);
    }
    return { form, fields, save };
}

function FormActions({
    client,
    processing,
    onSaveAnother,
}: {
    client: StoredClient | null;
    processing: boolean;
    onSaveAnother: () => void;
}) {
    return (
        <div className="flex flex-wrap justify-end gap-2">
            <Link
                href={client ? `/erp/crm/contacts/${client.id}` : '/erp/crm/contacts?type=client'}
                className={buttonClasses('secondary')}
            >
                {text.cancel}
            </Link>
            {!client && (
                <Button variant="secondary" disabled={processing} onClick={onSaveAnother}>
                    {text.saveAndNew}
                </Button>
            )}
            <Button type="submit" loading={processing}>
                {text.save}
            </Button>
        </div>
    );
}

export default function ClientForm({ firm, client }: Props) {
    const { form, fields, save } = useClientForm(client);
    const submit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        save(false);
    };
    const title = client ? text.edit(client.name) : text.create;
    return (
        <ErpLayout firmName={firm.name} title={title} description={client ? undefined : <p>{text.createHint}</p>}>
            <Head title={title} />
            <FlashStatus />
            <form ref={fields} onSubmit={submit} noValidate className="max-w-3xl space-y-6">
                <IdentityFields form={form} client={client} />
                <ReachFields form={form} />
                <AddressFields form={form} client={client} />
                {form.errors.revision && (
                    <Notice tone="danger" role="alert">
                        {form.errors.revision}
                    </Notice>
                )}
                <FormActions client={client} processing={form.processing} onSaveAnother={() => save(true)} />
            </form>
        </ErpLayout>
    );
}
